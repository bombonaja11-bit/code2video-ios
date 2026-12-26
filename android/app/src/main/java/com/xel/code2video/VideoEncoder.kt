package com.xel.code2video

import android.graphics.Bitmap
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer

/**
 * Encoder H.264 (AVC) ByteBuffer-input + [MediaMuxer] MP4.
 *
 * Input memakai `COLOR_FormatYUV420Flexible` dan [MediaCodec.getInputImage]
 * supaya layout plane (row/pixel stride, planar vs semi-planar) mengikuti
 * encoder perangkat. Konversi ARGB -> YUV420 BT.709 limited-range dengan
 * aritmetika integer; chroma dirata-rata dari blok 2x2. Metadata warna
 * BT.709/limited/SDR ditulis ke format encoder dan track muxer supaya
 * player tidak menebak BT.601 (warna meleset, terutama hijau/merah).
 *
 * Tidak thread-safe: semua panggilan dari satu thread yang sama
 * (RenderEngine memakai Dispatchers.Default secara serial).
 * Lebar/tinggi harus genap (syarat YUV420 + H.264).
 */
class H264Encoder(
    private val width: Int,
    private val height: Int,
    private val fps: Int,
    private val bitrate: Long,
    private val outFile: File,
    private val preferHardware: Boolean = true,
) {
    /** Nama encoder terpilih setelah start(), mis. c2.qti.avc.encoder. */
    var encoderName: String? = null
        private set
    private var codec: MediaCodec? = null
    private var muxer: MediaMuxer? = null
    private var trackIndex = -1
    private var muxerStarted = false
    private var started = false
    private var finished = false
    private var eosReceived = false
    private var lastFrameIndex = -1

    /**
     * Dicek di loop tunggu input/output (termasuk saat [finish]) supaya
     * tombol batal efektif juga di tahap menyelesaikan file, bukan
     * hanya antar frame. Di-set RenderEngine sebelum start.
     */
    var isCancelled: () -> Boolean = { false }

    /** Buffer piksel ARGB dipakai ulang antar frame. */
    private val pixels: IntArray

    /** Plane Y/U/V lokal untuk bulk-put ke buffer encoder. */
    private var yPlane = ByteArray(0)
    private var uPlane = ByteArray(0)
    private var vPlane = ByteArray(0)
    private var uvPlane = ByteArray(0)

    /** Sampel terkompresi yang keluar sebelum muxer start (jarang). */
    private val pendingSamples = mutableListOf<PendingSample>()

    private data class PendingSample(
        val bytes: ByteArray,
        val ptsUs: Long,
        val flags: Int,
    )

    init {
        require(width > 0 && height > 0) { "ukuran video tidak valid: ${width}x$height" }
        require(width % 2 == 0 && height % 2 == 0) {
            "lebar dan tinggi video harus genap untuk H.264 (dapat ${width}x$height)"
        }
        require(fps > 0) { "fps tidak valid: $fps" }
        // Long: width*height Int bisa overflow jadi kecil/negatif.
        require(width.toLong() * height.toLong() <= ProjectImporter.MAX_PIXELS) {
            "resolusi terlalu besar: ${width}x$height"
        }
        pixels = IntArray(width * height)
    }

    fun start() {
        check(!started && !finished) { "H264Encoder.start() dipanggil dua kali" }
        outFile.parentFile?.mkdirs()
        if (outFile.exists()) outFile.delete()
        val format = MediaFormat.createVideoFormat(
            MediaFormat.MIMETYPE_VIDEO_AVC, width, height,
        )
        format.setInteger(
            MediaFormat.KEY_COLOR_FORMAT,
            MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible,
        )
        format.setInteger(
            MediaFormat.KEY_BIT_RATE,
            bitrate.coerceIn(100_000L, 100_000_000L).toInt(),
        )
        format.setInteger(MediaFormat.KEY_FRAME_RATE, fps)
        // Metadata warna eksplisit, cocok dengan konversi BT.709 di
        // argbToYuv420. Sebagian encoder mengabaikannya di input;
        // onOutputFormatChanged memasangnya lagi ke format track.
        format.setInteger(
            MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709,
        )
        format.setInteger(
            MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED,
        )
        format.setInteger(
            MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
        )
        format.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
        // Profil/level sengaja tidak dipaksa: encoder perangkat memilih
        // yang didukung (memaksa High@4.1 gagal di sebagian perangkat
        // untuk 1080x1920@60).
        // Pilihan render: GPU mengutamakan encoder hardware
        // (Adreno/PowerVR/Mali/Xclipse lewat MediaCodec), Standar
        // mengutamakan encoder software. Kandidat dicoba berurutan;
        // configure yang gagal lanjut ke kandidat berikutnya, dan
        // terakhir fallback createEncoderByType bawaan sistem.
        val candidates = encoderCandidates(preferHardware)
        var lastError: Exception? = null
        for (name in candidates) {
            val createdCodec = try {
                if (name == null) {
                    MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
                } else {
                    MediaCodec.createByCodecName(name)
                }
            } catch (e: Exception) {
                lastError = e
                continue
            }
            try {
                createdCodec.configure(
                    format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE,
                )
                val createdMuxer = MediaMuxer(
                    outFile.absolutePath,
                    MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4,
                )
                codec = createdCodec
                muxer = createdMuxer
                encoderName = createdCodec.name
                createdCodec.start()
                started = true
                return
            } catch (e: Exception) {
                lastError = e
                try {
                    createdCodec.release()
                } catch (ignored: Exception) {
                }
                try {
                    muxer?.release()
                } catch (ignored: Exception) {
                }
                codec = null
                muxer = null
                encoderName = null
            }
        }
        outFile.delete()
        throw IllegalStateException(
            "Encoder H.264 gagal mulai: ${lastError?.message}",
            lastError,
        )
    }

    /**
     * Nama encoder AVC terurut sesuai preferensi, diakhiri null
     * (artinya createEncoderByType). Hardware dideteksi lewat
     * isHardwareAccelerated (API 29+) atau heuristik nama di API
     * lama (OMX.google dan c2.android adalah software).
     */
    private fun encoderCandidates(preferHardware: Boolean): List<String?> {
        val infos = try {
            MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
        } catch (e: Exception) {
            return listOf(null)
        }
        val encoders = infos.filter { info ->
            info.isEncoder && info.supportedTypes.any {
                it.equals(MediaFormat.MIMETYPE_VIDEO_AVC, ignoreCase = true)
            }
        }
        val preferred = encoders.filter { isHardware(it) == preferHardware }
        val rest = encoders.filter { isHardware(it) != preferHardware }
        val names = (preferred + rest).map { it.name }.distinct()
        return names + listOf(null)
    }

    private fun isHardware(info: MediaCodecInfo): Boolean {
        if (Build.VERSION.SDK_INT >= 29) {
            return info.isHardwareAccelerated
        }
        val name = info.name.lowercase()
        return !name.startsWith("omx.google") && !name.startsWith("c2.android")
    }

    /**
     * Encode satu frame. [bitmap] harus persis [width]x[height];
     * [frameIndex] menentukan PTS (`frameIndex / fps` detik).
     * Blokir sampai ada input buffer bebas (maks ~10 detik, sambil
     * men-drain output supaya encoder tidak macet).
     */
    fun encodeFrame(bitmap: Bitmap, frameIndex: Int) {
        check(started && !finished) { "H264Encoder belum start / sudah selesai" }
        require(bitmap.width == width && bitmap.height == height) {
            "bitmap ${bitmap.width}x${bitmap.height} tidak sama dengan " +
                "ukuran encoder ${width}x$height"
        }
        val activeCodec = codec ?: throw IllegalStateException("codec sudah dilepas")
        val inputIndex = dequeueInputBuffer(activeCodec)
        val ptsUs = frameIndex.toLong() * 1_000_000L / fps.toLong()
        try {
            val image = activeCodec.getInputImage(inputIndex)
                ?: throw IllegalStateException(
                    "Encoder H.264 perangkat ini tidak memberi input Image " +
                        "(COLOR_FormatYUV420Flexible tidak didukung)"
                )
            bitmap.getPixels(pixels, 0, width, 0, 0, width, height)
            argbToYuv420(image)
        } catch (e: Exception) {
            // Buffer yang sudah di-dequeue wajib dikembalikan kosong;
            // kalau tidak, buffer bocor dan codec macet selamanya.
            try {
                activeCodec.queueInputBuffer(inputIndex, 0, 0, ptsUs, 0)
            } catch (ignored: Exception) {
            }
            throw e
        } catch (e: OutOfMemoryError) {
            try {
                activeCodec.queueInputBuffer(inputIndex, 0, 0, ptsUs, 0)
            } catch (ignored: Exception) {
            }
            throw e
        }
        // Size 0: isi frame didefinisikan Image, bukan ByteBuffer
        // (pola yang sama dipakai CTS Android untuk input Image).
        activeCodec.queueInputBuffer(inputIndex, 0, 0, ptsUs, 0)
        lastFrameIndex = frameIndex
        drainOutput(endOfStream = false)
    }

    /**
     * Kirim EOS, drain sampai output EOS, stop muxer, lepas codec.
     * Mengembalikan [outFile] yang sudah final.
     */
    fun finish(): File {
        check(started && !finished) { "H264Encoder belum start / sudah selesai" }
        finished = true
        val activeCodec = codec ?: throw IllegalStateException("codec sudah dilepas")
        try {
            if (isCancelled()) throw RenderCancelledException()
            val inputIndex = dequeueInputBuffer(activeCodec)
            if (isCancelled()) {
                // Kembalikan buffer kosong sebelum batal (anti bocor).
                try {
                    activeCodec.queueInputBuffer(inputIndex, 0, 0, 0L, 0)
                } catch (ignored: Exception) {
                }
                throw RenderCancelledException()
            }
            val ptsUs = (lastFrameIndex.toLong() + 1L) * 1_000_000L / fps.toLong()
            activeCodec.queueInputBuffer(
                inputIndex, 0, 0, ptsUs, MediaCodec.BUFFER_FLAG_END_OF_STREAM,
            )
            drainOutput(endOfStream = true)
            if (!muxerStarted) {
                throw IllegalStateException("Encoder tidak menghasilkan format output")
            }
            val activeMuxer = muxer ?: throw IllegalStateException("muxer sudah dilepas")
            activeMuxer.stop()
        } catch (e: Exception) {
            outFile.delete()
            throw e
        } finally {
            releaseCodecAndMuxer()
        }
        if (!outFile.exists() || outFile.length() == 0L) {
            outFile.delete()
            throw IllegalStateException("File video hasil render kosong")
        }
        return outFile
    }

    /** Batalkan: lepas codec/muxer dan hapus file parsial. Idempoten. */
    fun cancel() {
        finished = true
        releaseCodecAndMuxer()
        outFile.delete()
    }

    private fun releaseCodecAndMuxer() {
        val activeCodec = codec
        codec = null
        if (activeCodec != null) {
            try {
                activeCodec.stop()
            } catch (ignored: Exception) {
            }
            try {
                activeCodec.release()
            } catch (ignored: Exception) {
            }
        }
        val activeMuxer = muxer
        muxer = null
        if (activeMuxer != null) {
            // stop() hanya di finish(); di jalur cancel muxer mungkin
            // belum start / belum ada sampel dan stop() akan throw.
            try {
                activeMuxer.release()
            } catch (ignored: Exception) {
            }
        }
        started = false
        pendingSamples.clear()
    }

    private fun dequeueInputBuffer(activeCodec: MediaCodec): Int {
        val deadline = System.currentTimeMillis() + INPUT_TIMEOUT_MS
        while (true) {
            if (isCancelled()) throw RenderCancelledException()
            val index = activeCodec.dequeueInputBuffer(10_000L)
            if (index >= 0) return index
            // Bebaskan output supaya input buffer kembali tersedia.
            drainOutput(endOfStream = false)
            if (System.currentTimeMillis() > deadline) {
                throw IllegalStateException(
                    "Encoder H.264 macet >10 detik menunggu input buffer " +
                        "(frame ${lastFrameIndex + 1})"
                )
            }
        }
    }

    private fun drainOutput(endOfStream: Boolean) {
        val activeCodec = codec ?: return
        val info = MediaCodec.BufferInfo()
        val deadline = System.currentTimeMillis() + INPUT_TIMEOUT_MS
        while (true) {
            // Deadline + batal dicek tiap iterasi, bukan hanya saat
            // TRY_AGAIN_LATER: codec yang terus mengembalikan kode
            // info/sampel tanpa EOS tidak boleh menggantung finish().
            if (isCancelled()) throw RenderCancelledException()
            if (System.currentTimeMillis() > deadline) {
                throw IllegalStateException(
                    "Encoder H.264 macet >10 detik saat drain output" +
                        if (endOfStream) " (menunggu EOS)" else ""
                )
            }
            val index = activeCodec.dequeueOutputBuffer(
                info,
                if (endOfStream) 10_000L else 0L,
            )
            when {
                index == MediaCodec.INFO_TRY_AGAIN_LATER -> {
                    if (!endOfStream) return
                    if (eosReceived) return
                    if (System.currentTimeMillis() > deadline) {
                        throw IllegalStateException(
                            "Encoder H.264 macet >10 detik menunggu output EOS"
                        )
                    }
                }
                index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    onOutputFormatChanged(activeCodec)
                }
                index >= 0 -> {
                    val isConfig =
                        info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                    if (info.size > 0 && !isConfig) {
                        val buffer = activeCodec.getOutputBuffer(index)
                            ?: throw IllegalStateException("output buffer encoder null")
                        writeOrBufferSample(buffer, info)
                    }
                    // Buffer codec-config (SPS/PPS) tidak ditulis sebagai
                    // sampel: csd-nya sudah ada di format track muxer.
                    val isEos = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                    activeCodec.releaseOutputBuffer(index, false)
                    if (isEos) {
                        eosReceived = true
                        return
                    }
                }
                else -> {
                    // INFO_OUTPUT_BUFFERS_CHANGED (deprecated) dan kode
                    // info lain: abaikan, getOutputBuffer selalu segar.
                    if (!endOfStream) return
                }
            }
        }
    }

    private fun onOutputFormatChanged(activeCodec: MediaCodec) {
        if (muxerStarted) {
            throw IllegalStateException("Format output encoder berubah dua kali")
        }
        val activeMuxer = muxer ?: throw IllegalStateException("muxer sudah dilepas")
        val outputFormat = activeCodec.outputFormat
        // Encoder sering tidak meneruskan metadata warna ke format
        // output; pasang BT.709/limited/SDR di format track supaya
        // MP4 final berlabel benar untuk player.
        try {
            outputFormat.setInteger(
                MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709,
            )
            outputFormat.setInteger(
                MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED,
            )
            outputFormat.setInteger(
                MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
            )
        } catch (ignored: Exception) {
            // Metadata gagal dipasang bukan alasan menggagalkan render.
        }
        trackIndex = activeMuxer.addTrack(outputFormat)
        activeMuxer.start()
        muxerStarted = true
        // Tulis sampel yang sempat keluar sebelum format diketahui.
        for (sample in pendingSamples) {
            val info = MediaCodec.BufferInfo()
            info.set(0, sample.bytes.size, sample.ptsUs, sample.flags)
            activeMuxer.writeSampleData(trackIndex, ByteBuffer.wrap(sample.bytes), info)
        }
        pendingSamples.clear()
    }

    private fun writeOrBufferSample(buffer: ByteBuffer, info: MediaCodec.BufferInfo) {
        if (muxerStarted) {
            val activeMuxer = muxer ?: throw IllegalStateException("muxer sudah dilepas")
            buffer.position(info.offset)
            buffer.limit(info.offset + info.size)
            activeMuxer.writeSampleData(trackIndex, buffer, info)
        } else {
            val bytes = ByteArray(info.size)
            val duplicate = buffer.duplicate()
            duplicate.position(info.offset)
            duplicate.limit(info.offset + info.size)
            duplicate.get(bytes)
            if (pendingSamples.size >= MAX_PENDING_SAMPLES) {
                throw IllegalStateException(
                    "Encoder H.264 tidak kunjung memberi format output"
                )
            }
            pendingSamples += PendingSample(bytes, info.presentationTimeUs, info.flags)
        }
    }

    /**
     * ARGB ([pixels]) -> plane Y/U/V [image], menghormati row/pixel
     * stride tiap plane (planar I420 maupun semi-planar NV12/NV21).
     * BT.709 limited range, integer (Kr=0.2126, Kb=0.0722):
     * Y  = ( 47R + 157G +  16B + 128) >> 8 + 16   (16..235)
     * U  = (-26R -  86G + 112B + 128) >> 8 + 128  (16..240)
     * V  = (112R - 102G -  10B + 128) >> 8 + 128  (16..240)
     * Chroma dari rata-rata RGB blok 2x2. Alpha diabaikan
     * (frame JPEG proyek opak; PNG kode transparan jadi hitam).
     */
    private fun argbToYuv420(image: android.media.Image) {
        val planes = image.planes
        val yBuffer = planes[0].buffer
        val uBuffer = planes[1].buffer
        val vBuffer = planes[2].buffer
        val yRowStride = planes[0].rowStride
        val uRowStride = planes[1].rowStride
        val vRowStride = planes[2].rowStride
        val yPixelStride = planes[0].pixelStride
        val uPixelStride = planes[1].pixelStride
        val vPixelStride = planes[2].pixelStride
        val halfW = width / 2
        val halfH = height / 2

        // Tulis ke ByteArray lokal lalu bulk-put sekali per plane.
        // ByteBuffer.put absolut per byte (cara lama) jauh lebih
        // lambat: bounds-check + akses direct buffer 3 juta kali
        // per frame 1080x1920.
        // Stride dari encoder bisa absurd di perangkat rusak: cek
        // Long sebelum alokasi plane (overflow Int = alokasi kecil
        // lalu IndexOutOfBounds di tengah frame).
        require(yRowStride.toLong() * height <= MAX_PLANE_BYTES) {
            "row stride encoder tidak masuk akal: $yRowStride"
        }
        require(uRowStride.toLong() * halfH <= MAX_PLANE_BYTES &&
            vRowStride.toLong() * halfH <= MAX_PLANE_BYTES) {
            "row stride chroma encoder tidak masuk akal: $uRowStride/$vRowStride"
        }
        if (yPixelStride == 1) {
            if (yPlane.size < yRowStride * height) yPlane = ByteArray(yRowStride * height)
        }
        val planarChroma = uPixelStride == 1 && vPixelStride == 1
        val interleavedChroma = uPixelStride == 2 && vPixelStride == 2
        if (planarChroma) {
            if (uPlane.size < uRowStride * halfH) uPlane = ByteArray(uRowStride * halfH)
            if (vPlane.size < vRowStride * halfH) vPlane = ByteArray(vRowStride * halfH)
        } else if (interleavedChroma) {
            if (uvPlane.size < uRowStride * halfH) uvPlane = ByteArray(uRowStride * halfH)
        }
        // NV12 (U duluan) vs NV21 (V duluan): buffer yang kapasitasnya
        // lebih besar mulai lebih awal di memori bersama.
        val uFirst = uBuffer.capacity() >= vBuffer.capacity()

        var y = 0
        while (y < height) {
            val row0 = y * width
            val row1 = row0 + width
            val yRow0 = y * yRowStride
            val yRow1 = (y + 1) * yRowStride
            val uRow = (y / 2) * uRowStride
            val vRow = (y / 2) * vRowStride
            var x = 0
            while (x < width) {
                val p00 = pixels[row0 + x]
                val p01 = pixels[row0 + x + 1]
                val p10 = pixels[row1 + x]
                val p11 = pixels[row1 + x + 1]

                if (yPixelStride == 1) {
                    yPlane[yRow0 + x] = luma(p00).toByte()
                    yPlane[yRow0 + x + 1] = luma(p01).toByte()
                    yPlane[yRow1 + x] = luma(p10).toByte()
                    yPlane[yRow1 + x + 1] = luma(p11).toByte()
                } else {
                    yBuffer.put(yRow0 + x * yPixelStride, luma(p00).toByte())
                    yBuffer.put(yRow0 + (x + 1) * yPixelStride, luma(p01).toByte())
                    yBuffer.put(yRow1 + x * yPixelStride, luma(p10).toByte())
                    yBuffer.put(yRow1 + (x + 1) * yPixelStride, luma(p11).toByte())
                }

                val r = (((p00 shr 16) and 0xFF) + ((p01 shr 16) and 0xFF) +
                    ((p10 shr 16) and 0xFF) + ((p11 shr 16) and 0xFF)) shr 2
                val g = (((p00 shr 8) and 0xFF) + ((p01 shr 8) and 0xFF) +
                    ((p10 shr 8) and 0xFF) + ((p11 shr 8) and 0xFF)) shr 2
                val b = ((p00 and 0xFF) + (p01 and 0xFF) +
                    (p10 and 0xFF) + (p11 and 0xFF)) shr 2
                val u = (((-26 * r - 86 * g + 112 * b + 128) shr 8) + 128)
                    .coerceIn(16, 240).toByte()
                val v = (((112 * r - 102 * g - 10 * b + 128) shr 8) + 128)
                    .coerceIn(16, 240).toByte()
                val cx = x / 2
                when {
                    planarChroma -> {
                        uPlane[uRow + cx] = u
                        vPlane[vRow + cx] = v
                    }
                    interleavedChroma -> {
                        val i = uRow + cx * 2
                        if (uFirst) {
                            uvPlane[i] = u; uvPlane[i + 1] = v
                        } else {
                            uvPlane[i] = v; uvPlane[i + 1] = u
                        }
                    }
                    else -> {
                        uBuffer.put(uRow + cx * uPixelStride, u)
                        vBuffer.put(vRow + cx * vPixelStride, v)
                    }
                }
                x += 2
            }
            y += 2
        }

        if (yPixelStride == 1) {
            yBuffer.position(0)
            yBuffer.put(yPlane, 0, yRowStride * (height - 1) + width)
        }
        when {
            planarChroma -> {
                uBuffer.position(0)
                uBuffer.put(uPlane, 0, uRowStride * (halfH - 1) + halfW)
                vBuffer.position(0)
                vBuffer.put(vPlane, 0, vRowStride * (halfH - 1) + halfW)
            }
            interleavedChroma -> {
                val first = if (uFirst) uBuffer else vBuffer
                first.position(0)
                first.put(uvPlane, 0, uRowStride * (halfH - 1) + width)
            }
        }
    }

    private fun luma(pixel: Int): Int {
        val r = (pixel shr 16) and 0xFF
        val g = (pixel shr 8) and 0xFF
        val b = pixel and 0xFF
        val y = ((47 * r + 157 * g + 16 * b + 128) shr 8) + 16
        return y.coerceIn(16, 235)
    }

    companion object {
        private const val INPUT_TIMEOUT_MS = 10_000L
        private const val MAX_PENDING_SAMPLES = 64
        private const val MAX_PLANE_BYTES = 64L * 1024 * 1024
    }
}
