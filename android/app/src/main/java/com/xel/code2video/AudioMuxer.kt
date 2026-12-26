package com.xel.code2video

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer
import java.util.ArrayDeque

/**
 * Tahap 2 render proyek: gabungkan audio `public/` ke video silent.
 * Cerminan `muxAudio` di iOS (ProjectRenderer.swift):
 * track video disalin terkompresi apa adanya (tanpa re-encode),
 * audio di-decode PCM 16-bit lalu encode AAC-LC 160 kbps,
 * dipotong sepanjang [durationSec].
 *
 * Sampel kedua track ditulis ke muxer ter-interleave menurut PTS.
 * Muxer baru start setelah format output encoder AAC diketahui
 * (track audio ditambahkan saat itu); sampai saat itu sampel audio
 * terkompresi ditahan di antrean kecil dan video baru dibaca
 * satu sampel di muka, jadi memori tetap datar untuk video panjang.
 *
 * Semua kegagalan melempar [IllegalStateException] dan menghapus
 * [outFile]; pemanggil (RenderEngine) fallback ke video silent.
 * Blokir thread pemanggil: jalankan di background dispatcher.
 */
object AudioMuxer {

    fun mux(
        videoFile: File,
        audioFile: File,
        outFile: File,
        durationSec: Double,
        isCancelled: () -> Boolean = { false },
    ) {
        if (outFile.exists()) outFile.delete()
        outFile.parentFile?.mkdirs()
        val session = MuxSession(videoFile, audioFile, outFile, durationSec, isCancelled)
        try {
            session.run()
        } catch (e: RenderCancelledException) {
            // Batal bukan kegagalan mux: jangan dibungkus/fallback
            // ke video silent oleh pemanggil.
            outFile.delete()
            throw e
        } catch (e: IllegalStateException) {
            outFile.delete()
            throw e
        } catch (e: Exception) {
            outFile.delete()
            throw IllegalStateException("Mux audio gagal: ${e.message}", e)
        } finally {
            session.release()
        }
        if (!outFile.exists() || outFile.length() == 0L) {
            outFile.delete()
            throw IllegalStateException("Mux audio menghasilkan file kosong")
        }
    }

    /** AudioSpecificConfig AAC-LC (csd-0) dari sample rate + channel. */
    internal fun aacCsd0(sampleRate: Int, channels: Int): ByteArray {
        val sfIndex = SAMPLING_FREQUENCY_INDEX[sampleRate]
            ?: throw IllegalStateException(
                "Sample rate audio $sampleRate Hz tidak didukung AAC"
            )
        // 5 bit audioObjectType (2 = AAC LC), 4 bit samplingFrequencyIndex,
        // 4 bit channelConfiguration, 3 bit GASpecificConfig (semua 0).
        val byte0 = (2 shl 3) or (sfIndex shr 1)
        val byte1 = ((sfIndex and 1) shl 7) or (channels shl 3)
        return byteArrayOf(byte0.toByte(), byte1.toByte())
    }

    private val SAMPLING_FREQUENCY_INDEX = mapOf(
        96000 to 0, 88200 to 1, 64000 to 2, 48000 to 3, 44100 to 4,
        32000 to 5, 24000 to 6, 22050 to 7, 16000 to 8, 12000 to 9,
        11025 to 10, 8000 to 11,
    )

    private data class Sample(val bytes: ByteArray, val ptsUs: Long, val flags: Int)

    private class MuxSession(
        private val videoFile: File,
        private val audioFile: File,
        private val outFile: File,
        durationSec: Double,
        private val isCancelled: () -> Boolean,
    ) {
        // Cap durasi: nilai absurd/NaN tidak boleh membuat
        // durationUs * sampleRate overflow di setup().
        private val durationUs: Long =
            if (durationSec > 0.0 && durationSec.isFinite()) {
                (minOf(durationSec, MAX_DURATION_SEC) * 1_000_000.0).toLong()
            } else {
                (MAX_DURATION_SEC * 1_000_000.0).toLong()
            }

        private var videoExtractor: MediaExtractor? = null
        private var audioExtractor: MediaExtractor? = null
        private var decoder: MediaCodec? = null
        private var encoder: MediaCodec? = null
        private var muxer: MediaMuxer? = null

        private var sampleRate = 0
        private var channels = 0
        private var rawPcm = false
        private var audioStartPtsUs = 0L
        private var maxPcmSamples = 0L

        private var videoTrackIndex = -1
        private var audioTrackIndex = -1
        private var muxerStarted = false

        // Antrean PCM 16-bit hasil decode, menunggu masuk encoder AAC.
        private val pcmQueue = ArrayDeque<ByteArray>()
        private var pcmHeadOffset = 0
        private var pcmQueuedBytes = 0L
        private var pcmSamplesFed = 0L
        private var pcmSourceDone = false
        private var decoderInputDone = false
        private var encoderInputDone = false
        private var encoderDone = false

        private var pendingVideo: Sample? = null
        private var videoDoneReading = false
        private val pendingAudio = ArrayDeque<Sample>()
        private var lastAudioPtsUs = -1L
        private var videoSamplesWritten = 0
        private var audioSamplesWritten = 0

        fun run() {
            setup()
            var lastProgressMs = System.currentTimeMillis()
            while (true) {
                if (isCancelled()) throw RenderCancelledException()
                var progressed = false
                if (rawPcm) {
                    progressed = pumpRawPcm() || progressed
                } else {
                    progressed = pumpDecoderInput() || progressed
                    progressed = pumpDecoderOutput() || progressed
                }
                progressed = pumpEncoderInput() || progressed
                progressed = pumpEncoderOutput() || progressed
                progressed = readVideoAhead() || progressed
                progressed = writeReadySamples() || progressed

                if (videoDoneReading && pendingVideo == null &&
                    encoderDone && pendingAudio.isEmpty()
                ) {
                    break
                }
                if (progressed) {
                    lastProgressMs = System.currentTimeMillis()
                } else {
                    if (System.currentTimeMillis() - lastProgressMs > WATCHDOG_MS) {
                        throw IllegalStateException(
                            "Mux audio macet >15 detik " +
                                "(video selesai=$videoDoneReading, " +
                                "audio selesai=$encoderDone, muxer mulai=$muxerStarted)"
                        )
                    }
                    Thread.sleep(2L)
                }
            }
            if (!muxerStarted) {
                throw IllegalStateException("Encoder AAC tidak menghasilkan format output")
            }
            if (videoSamplesWritten == 0) {
                throw IllegalStateException("Track video hasil render kosong")
            }
            if (audioSamplesWritten == 0) {
                throw IllegalStateException("Audio tidak menghasilkan sampel AAC")
            }
            if (isCancelled()) throw RenderCancelledException()
            val activeMuxer = muxer ?: throw IllegalStateException("muxer sudah dilepas")
            activeMuxer.stop()
        }

        fun release() {
            stopAndRelease(encoder)
            encoder = null
            stopAndRelease(decoder)
            decoder = null
            try {
                muxer?.release()
            } catch (ignored: Exception) {
            }
            muxer = null
            try {
                videoExtractor?.release()
            } catch (ignored: Exception) {
            }
            videoExtractor = null
            try {
                audioExtractor?.release()
            } catch (ignored: Exception) {
            }
            audioExtractor = null
        }

        private fun stopAndRelease(codec: MediaCodec?) {
            if (codec == null) return
            try {
                codec.stop()
            } catch (ignored: Exception) {
            }
            try {
                codec.release()
            } catch (ignored: Exception) {
            }
        }

        private fun setup() {
            val videoEx = MediaExtractor()
            videoExtractor = videoEx
            videoEx.setDataSource(videoFile.absolutePath)
            val videoTrack = findTrack(videoEx, "video/")
                ?: throw IllegalStateException("Track video hasil render tidak ditemukan")
            videoEx.selectTrack(videoTrack)
            val videoFormat = videoEx.getTrackFormat(videoTrack)

            val audioEx = MediaExtractor()
            audioExtractor = audioEx
            audioEx.setDataSource(audioFile.absolutePath)
            val audioTrack = findTrack(audioEx, "audio/")
                ?: throw IllegalStateException(
                    "Track audio tidak ditemukan di ${audioFile.name}"
                )
            audioEx.selectTrack(audioTrack)
            val audioFormat = audioEx.getTrackFormat(audioTrack)
            val audioMime = audioFormat.getString(MediaFormat.KEY_MIME)
                ?: throw IllegalStateException("Format audio tidak dikenal")
            sampleRate = intOrDefault(audioFormat, MediaFormat.KEY_SAMPLE_RATE, 0)
            channels = intOrDefault(audioFormat, MediaFormat.KEY_CHANNEL_COUNT, 0)
            if (sampleRate <= 0 || channels <= 0) {
                throw IllegalStateException(
                    "Format audio tidak lengkap (rate=$sampleRate, channel=$channels)"
                )
            }
            if (channels > 2) {
                throw IllegalStateException(
                    "Audio $channels channel belum didukung (maks stereo)"
                )
            }
            // Validasi sample rate terhadap tabel AAC sejak awal.
            aacCsd0(sampleRate, channels)
            rawPcm = audioMime == MediaFormat.MIMETYPE_AUDIO_RAW
            if (rawPcm) {
                // WAV: sampel extractor adalah PCM mentah; hanya
                // 16-bit yang ditangani jalur ini.
                val pcmEncoding = intOrDefault(
                    audioFormat,
                    MediaFormat.KEY_PCM_ENCODING,
                    AudioFormat.ENCODING_PCM_16BIT,
                )
                if (pcmEncoding != AudioFormat.ENCODING_PCM_16BIT) {
                    throw IllegalStateException(
                        "WAV bukan PCM 16-bit (encoding $pcmEncoding) belum didukung"
                    )
                }
            }
            val firstSampleTime = audioEx.sampleTime
            audioStartPtsUs = if (firstSampleTime > 0L) {
                minOf(firstSampleTime, 1_000_000L)
            } else {
                0L
            }
            val audioDurationUs = maxOf(durationUs - audioStartPtsUs, 0L)
            maxPcmSamples = audioDurationUs / 1_000_000L * sampleRate.toLong() +
                audioDurationUs % 1_000_000L * sampleRate.toLong() / 1_000_000L

            val createdMuxer = MediaMuxer(
                outFile.absolutePath,
                MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4,
            )
            muxer = createdMuxer
            videoTrackIndex = createdMuxer.addTrack(videoFormat)

            if (!rawPcm) {
                // Minta PCM 16-bit dan ruang input besar (frame FLAC
                // bisa jauh lebih besar dari default decoder).
                try {
                    audioFormat.setInteger(
                        MediaFormat.KEY_PCM_ENCODING,
                        AudioFormat.ENCODING_PCM_16BIT,
                    )
                } catch (ignored: Exception) {
                }
                val existingMax = intOrDefault(audioFormat, MediaFormat.KEY_MAX_INPUT_SIZE, 0)
                if (existingMax < MIN_DECODER_INPUT_SIZE) {
                    try {
                        audioFormat.setInteger(
                            MediaFormat.KEY_MAX_INPUT_SIZE,
                            MIN_DECODER_INPUT_SIZE,
                        )
                    } catch (ignored: Exception) {
                    }
                }
                val createdDecoder = try {
                    MediaCodec.createDecoderByType(audioMime)
                } catch (e: Exception) {
                    throw IllegalStateException(
                        "Codec audio $audioMime tidak didukung di HP ini", e,
                    )
                }
                decoder = createdDecoder
                createdDecoder.configure(audioFormat, null, null, 0)
                createdDecoder.start()
            }

            val encoderFormat = MediaFormat.createAudioFormat(
                MediaFormat.MIMETYPE_AUDIO_AAC, sampleRate, channels,
            )
            encoderFormat.setInteger(
                MediaFormat.KEY_AAC_PROFILE,
                MediaCodecInfo.CodecProfileLevel.AACObjectLC,
            )
            encoderFormat.setInteger(MediaFormat.KEY_BIT_RATE, AAC_BITRATE)
            encoderFormat.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 16 * 1024)
            encoderFormat.setByteBuffer(
                "csd-0",
                ByteBuffer.wrap(aacCsd0(sampleRate, channels)),
            )
            val createdEncoder =
                MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
            encoder = createdEncoder
            createdEncoder.configure(
                encoderFormat, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE,
            )
            createdEncoder.start()
        }

        private fun findTrack(extractor: MediaExtractor, mimePrefix: String): Int? {
            for (i in 0 until extractor.trackCount) {
                val mime = extractor.getTrackFormat(i)
                    .getString(MediaFormat.KEY_MIME) ?: continue
                if (mime.startsWith(mimePrefix)) return i
            }
            return null
        }

        private fun intOrDefault(format: MediaFormat, key: String, fallback: Int): Int {
            return try {
                format.getInteger(key)
            } catch (e: Exception) {
                fallback
            }
        }

        // ---- Sumber PCM: decoder (mp3/m4a/aac/flac) atau raw (wav) ----

        private fun pumpDecoderInput(): Boolean {
            val activeDecoder = decoder ?: return false
            val extractor = audioExtractor ?: return false
            if (decoderInputDone) return false
            val sampleTime = extractor.sampleTime
            val inputIndex = activeDecoder.dequeueInputBuffer(0L)
            if (inputIndex < 0) return false
            if (sampleTime < 0L || sampleTime >= durationUs) {
                activeDecoder.queueInputBuffer(
                    inputIndex, 0, 0, maxOf(sampleTime, 0L),
                    MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                )
                decoderInputDone = true
                return true
            }
            val buffer = activeDecoder.getInputBuffer(inputIndex)
            if (buffer == null) {
                // Kembalikan buffer kosong: buffer ter-dequeue yang
                // tidak di-queue bocor dan codec macet.
                try {
                    activeDecoder.queueInputBuffer(inputIndex, 0, 0, 0L, 0)
                } catch (ignored: Exception) {
                }
                throw IllegalStateException("Input buffer decoder audio null")
            }
            val sampleSize = extractor.sampleSize
            if (sampleSize > buffer.capacity().toLong()) {
                try {
                    activeDecoder.queueInputBuffer(inputIndex, 0, 0, 0L, 0)
                } catch (ignored: Exception) {
                }
                throw IllegalStateException(
                    "Sampel audio terlalu besar untuk decoder " +
                        "($sampleSize byte > ${buffer.capacity()} byte)"
                )
            }
            buffer.clear()
            val read = extractor.readSampleData(buffer, 0)
            if (read < 0) {
                activeDecoder.queueInputBuffer(
                    inputIndex, 0, 0, sampleTime,
                    MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                )
                decoderInputDone = true
                return true
            }
            activeDecoder.queueInputBuffer(inputIndex, 0, read, sampleTime, 0)
            extractor.advance()
            return true
        }

        private fun pumpDecoderOutput(): Boolean {
            val activeDecoder = decoder ?: return false
            if (pcmSourceDone) return false
            // Backpressure: antrean PCM terbatas. Decoder berhenti
            // dipompa sampai encoder AAC mengonsumsi; tanpa ini
            // decoder yang lebih cepat dari encoder menumpuk PCM
            // seluruh durasi di RAM (OOM di audio panjang).
            if (pcmQueuedBytes >= MAX_PCM_QUEUE_BYTES) return false
            val info = MediaCodec.BufferInfo()
            val index = activeDecoder.dequeueOutputBuffer(info, 0L)
            return when {
                index == MediaCodec.INFO_TRY_AGAIN_LATER -> false
                index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    checkDecoderOutputFormat(activeDecoder.outputFormat)
                    true
                }
                index >= 0 -> {
                    if (info.size > 0) {
                        val buffer = activeDecoder.getOutputBuffer(index)
                            ?: throw IllegalStateException("Output buffer decoder audio null")
                        val bytes = ByteArray(info.size)
                        val duplicate = buffer.duplicate()
                        duplicate.position(info.offset)
                        duplicate.limit(info.offset + info.size)
                        duplicate.get(bytes)
                        enqueuePcm(bytes)
                    }
                    val isEos =
                        info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                    activeDecoder.releaseOutputBuffer(index, false)
                    if (isEos) pcmSourceDone = true
                    true
                }
                else -> true
            }
        }

        private fun checkDecoderOutputFormat(format: MediaFormat) {
            val outRate = intOrDefault(format, MediaFormat.KEY_SAMPLE_RATE, sampleRate)
            val outChannels = intOrDefault(format, MediaFormat.KEY_CHANNEL_COUNT, channels)
            val pcmEncoding = intOrDefault(
                format, MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT,
            )
            if (outRate != sampleRate || outChannels != channels) {
                throw IllegalStateException(
                    "Decoder audio mengubah format " +
                        "(${sampleRate}Hz/${channels}ch -> ${outRate}Hz/${outChannels}ch)"
                )
            }
            if (pcmEncoding != AudioFormat.ENCODING_PCM_16BIT) {
                throw IllegalStateException(
                    "Decoder audio menghasilkan PCM bukan 16-bit (encoding $pcmEncoding)"
                )
            }
        }

        private fun pumpRawPcm(): Boolean {
            val extractor = audioExtractor ?: return false
            if (pcmSourceDone) return false
            if (pcmQueuedBytes >= MAX_PCM_QUEUE_BYTES) return false
            val sampleTime = extractor.sampleTime
            if (sampleTime < 0L || sampleTime >= durationUs) {
                pcmSourceDone = true
                return true
            }
            val sampleSize = extractor.sampleSize
            if (sampleSize <= 0L) {
                extractor.advance()
                return true
            }
            if (sampleSize > MAX_RAW_SAMPLE_SIZE) {
                throw IllegalStateException("Sampel PCM WAV terlalu besar ($sampleSize byte)")
            }
            val bytes = ByteArray(sampleSize.toInt())
            val read = extractor.readSampleData(ByteBuffer.wrap(bytes), 0)
            if (read > 0) {
                enqueuePcm(if (read < bytes.size) bytes.copyOf(read) else bytes)
            }
            extractor.advance()
            return true
        }

        private fun enqueuePcm(bytes: ByteArray) {
            if (bytes.isEmpty()) return
            pcmQueue.addLast(bytes)
            pcmQueuedBytes += bytes.size.toLong()
        }

        // ---- Encoder AAC ----

        private fun pumpEncoderInput(): Boolean {
            val activeEncoder = encoder ?: return false
            if (encoderInputDone) return false
            val frameBytes = channels * 2
            val remainingSamples = maxPcmSamples - pcmSamplesFed
            val aacFrameBytes = AAC_FRAME_SAMPLES * frameBytes
            // Tunggu PCM terkumpul satu frame AAC penuh (kecuali sumber
            // habis / sisa trim tinggal sedikit) supaya feed tidak
            // sepotong-sepotong; antrean PCM tetap terpompa terpisah.
            if (pcmQueuedBytes == 0L && !pcmSourceDone && remainingSamples > 0L) {
                return false
            }
            if (pcmQueuedBytes < aacFrameBytes.toLong() &&
                !pcmSourceDone &&
                remainingSamples > AAC_FRAME_SAMPLES.toLong()
            ) {
                return false
            }
            val inputIndex = activeEncoder.dequeueInputBuffer(0L)
            if (inputIndex < 0) return false
            val ptsUs = audioStartPtsUs +
                pcmSamplesFed * 1_000_000L / sampleRate.toLong()
            if (remainingSamples <= 0L || pcmQueuedBytes == 0L) {
                // Sumber habis atau sudah mencapai batas trim durasi.
                activeEncoder.queueInputBuffer(
                    inputIndex, 0, 0, ptsUs, MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                )
                encoderInputDone = true
                pcmQueue.clear()
                pcmQueuedBytes = 0L
                pcmHeadOffset = 0
                return true
            }
            val buffer = activeEncoder.getInputBuffer(inputIndex)
            if (buffer == null) {
                try {
                    activeEncoder.queueInputBuffer(inputIndex, 0, 0, ptsUs, 0)
                } catch (ignored: Exception) {
                }
                throw IllegalStateException("Input buffer encoder AAC null")
            }
            val capacityAligned = buffer.capacity() / frameBytes * frameBytes
            var feedBytes = minOf(
                pcmQueuedBytes,
                minOf(capacityAligned.toLong(), remainingSamples * frameBytes.toLong()),
            ).toInt()
            feedBytes = feedBytes / frameBytes * frameBytes
            if (feedBytes <= 0) {
                // Kapasitas buffer lebih kecil dari satu frame PCM:
                // kembalikan buffer kosong dan laporkan sebagai macet
                // lewat watchdog bila berulang.
                activeEncoder.queueInputBuffer(inputIndex, 0, 0, ptsUs, 0)
                return false
            }
            buffer.clear()
            var copied = 0
            while (copied < feedBytes) {
                val head = pcmQueue.peekFirst()
                    ?: throw IllegalStateException("Antrean PCM tidak konsisten")
                val available = head.size - pcmHeadOffset
                val take = minOf(available, feedBytes - copied)
                buffer.put(head, pcmHeadOffset, take)
                copied += take
                pcmHeadOffset += take
                if (pcmHeadOffset >= head.size) {
                    pcmQueue.pollFirst()
                    pcmHeadOffset = 0
                }
            }
            pcmQueuedBytes -= feedBytes.toLong()
            activeEncoder.queueInputBuffer(inputIndex, 0, feedBytes, ptsUs, 0)
            pcmSamplesFed += (feedBytes / frameBytes).toLong()
            return true
        }

        private fun pumpEncoderOutput(): Boolean {
            val activeEncoder = encoder ?: return false
            if (encoderDone) return false
            // Sampel AAC tertunda (menunggu interleave video) juga
            // terbatas; writeReadySamples mengosongkannya mengikuti
            // PTS video, jadi ini tidak deadlock.
            // Sebelum muxer start tetap pompa: format-changed encoder
            // harus bisa tercapai untuk memulai muxer.
            if (muxerStarted && pendingAudio.size >= MAX_PENDING_AUDIO_SAMPLES) return false
            val info = MediaCodec.BufferInfo()
            val index = activeEncoder.dequeueOutputBuffer(info, 0L)
            return when {
                index == MediaCodec.INFO_TRY_AGAIN_LATER -> false
                index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    onEncoderFormatChanged(activeEncoder)
                    true
                }
                index >= 0 -> {
                    val isConfig =
                        info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                    if (info.size > 0 && !isConfig) {
                        var ptsUs = info.presentationTimeUs
                        if (ptsUs < durationUs) {
                            // PTS audio wajib naik monoton untuk muxer.
                            if (ptsUs <= lastAudioPtsUs) {
                                ptsUs = lastAudioPtsUs +
                                    AAC_FRAME_SAMPLES.toLong() * 1_000_000L /
                                    sampleRate.toLong()
                            }
                            if (ptsUs < durationUs) {
                                val buffer = activeEncoder.getOutputBuffer(index)
                                    ?: throw IllegalStateException(
                                        "Output buffer encoder AAC null"
                                    )
                                val bytes = ByteArray(info.size)
                                val duplicate = buffer.duplicate()
                                duplicate.position(info.offset)
                                duplicate.limit(info.offset + info.size)
                                duplicate.get(bytes)
                                pendingAudio.addLast(
                                    Sample(bytes, ptsUs, info.flags and
                                        MediaCodec.BUFFER_FLAG_KEY_FRAME)
                                )
                                lastAudioPtsUs = ptsUs
                            }
                        }
                    }
                    val isEos =
                        info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                    activeEncoder.releaseOutputBuffer(index, false)
                    if (isEos) encoderDone = true
                    true
                }
                else -> true
            }
        }

        private fun onEncoderFormatChanged(activeEncoder: MediaCodec) {
            if (muxerStarted) {
                throw IllegalStateException("Format output encoder AAC berubah dua kali")
            }
            val format = activeEncoder.outputFormat
            // Sebagian encoder tidak menyertakan csd-0 di format output;
            // muxer MP4 membutuhkannya untuk track AAC.
            val hasCsd = try {
                format.getByteBuffer("csd-0") != null
            } catch (e: Exception) {
                false
            }
            if (!hasCsd) {
                try {
                    format.setByteBuffer(
                        "csd-0",
                        ByteBuffer.wrap(aacCsd0(sampleRate, channels)),
                    )
                } catch (ignored: Exception) {
                    // addTrack di bawah yang menentukan gagal/tidaknya.
                }
            }
            val activeMuxer = muxer ?: throw IllegalStateException("muxer sudah dilepas")
            audioTrackIndex = activeMuxer.addTrack(format)
            activeMuxer.start()
            muxerStarted = true
        }

        // ---- Video copy + interleave ----

        private fun readVideoAhead(): Boolean {
            val extractor = videoExtractor ?: return false
            if (pendingVideo != null || videoDoneReading) return false
            val sampleTime = extractor.sampleTime
            if (sampleTime < 0L) {
                videoDoneReading = true
                return true
            }
            val sampleSize = extractor.sampleSize
            if (sampleSize <= 0L) {
                extractor.advance()
                return true
            }
            if (sampleSize > MAX_VIDEO_SAMPLE_SIZE) {
                throw IllegalStateException(
                    "Sampel video terlalu besar ($sampleSize byte)"
                )
            }
            val bytes = ByteArray(sampleSize.toInt())
            val read = extractor.readSampleData(ByteBuffer.wrap(bytes), 0)
            if (read <= 0) {
                videoDoneReading = true
                return true
            }
            val flags = if (
                extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
            ) {
                MediaCodec.BUFFER_FLAG_KEY_FRAME
            } else {
                0
            }
            pendingVideo = Sample(
                if (read < bytes.size) bytes.copyOf(read) else bytes,
                sampleTime,
                flags,
            )
            extractor.advance()
            return true
        }

        /**
         * Tulis sampel yang urutan PTS-nya sudah pasti. Bila hanya satu
         * track yang punya sampel tertunda dan track lain belum selesai,
         * tunggu (pipeline track lain tetap terpompa di loop utama),
         * supaya interleave muxer tetap kronologis.
         */
        private fun writeReadySamples(): Boolean {
            if (!muxerStarted) return false
            val activeMuxer = muxer ?: return false
            var wroteAny = false
            while (true) {
                val video = pendingVideo
                val audio = pendingAudio.peekFirst()
                when {
                    video != null && audio != null -> {
                        if (video.ptsUs <= audio.ptsUs) {
                            writeSample(activeMuxer, videoTrackIndex, video)
                            pendingVideo = null
                            videoSamplesWritten++
                        } else {
                            writeSample(activeMuxer, audioTrackIndex, audio)
                            pendingAudio.pollFirst()
                            audioSamplesWritten++
                        }
                        wroteAny = true
                    }
                    video != null && encoderDone -> {
                        writeSample(activeMuxer, videoTrackIndex, video)
                        pendingVideo = null
                        videoSamplesWritten++
                        wroteAny = true
                    }
                    audio != null && videoDoneReading && pendingVideo == null -> {
                        writeSample(activeMuxer, audioTrackIndex, audio)
                        pendingAudio.pollFirst()
                        audioSamplesWritten++
                        wroteAny = true
                    }
                    else -> return wroteAny
                }
            }
        }

        private fun writeSample(muxer: MediaMuxer, trackIndex: Int, sample: Sample) {
            val info = MediaCodec.BufferInfo()
            info.set(0, sample.bytes.size, sample.ptsUs, sample.flags)
            muxer.writeSampleData(trackIndex, ByteBuffer.wrap(sample.bytes), info)
        }

        companion object {
            private const val AAC_BITRATE = 160_000
            private const val AAC_FRAME_SAMPLES = 1024
            private const val MIN_DECODER_INPUT_SIZE = 256 * 1024
            private const val MAX_RAW_SAMPLE_SIZE = 4L * 1024L * 1024L
            private const val MAX_VIDEO_SAMPLE_SIZE = 64L * 1024L * 1024L
            private const val WATCHDOG_MS = 15_000L
            private const val MAX_DURATION_SEC = 3_600.0
            /** ~5 detik PCM stereo 48 kHz; cukup untuk pipeline AAC. */
            private const val MAX_PCM_QUEUE_BYTES = 1L * 1024 * 1024
            private const val MAX_PENDING_AUDIO_SAMPLES = 256
        }
    }
}
