//! Android platform code, all through JNI and the NDK (no Java in the APK):
//! gallery access via MediaStore, video decoding with MediaCodec into an ImageReader,
//! and MP4 export with MediaCodec + MediaMuxer into Movies/EditFly.
use crate::export::{AudioPart, Encoder};
use crate::media::{self, Image, Item, Source};
use jni::objects::{JObject, JValue};
use jni::{jni_sig, jni_str, Env};
use ndk::media::image_reader::{AcquireResult, ImageFormat, ImageReader};
use ndk::media::media_codec::{DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection};
use ndk::media::media_format::MediaFormat;
use ndk_sys as ffi;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type JResult<T> = jni::errors::Result<T>;

static VM: AtomicUsize = AtomicUsize::new(0);
static ACT: AtomicUsize = AtomicUsize::new(0);

pub fn init(app: &winit::platform::android::activity::AndroidApp) {
    VM.store(app.vm_as_ptr() as usize, Ordering::Release);
    ACT.store(app.activity_as_ptr() as usize, Ordering::Release);
    // Manifest locks phones to portrait; tablets (smallest width >= 600dp) may rotate to get the landscape layout.
    with_env(|env, act| {
        let res = env.call_method(act, jni_str!("getResources"), jni_sig!("()Landroid/content/res/Resources;"), &[])?.l()?;
        let cfg = env.call_method(&res, jni_str!("getConfiguration"), jni_sig!("()Landroid/content/res/Configuration;"), &[])?.l()?;
        if env.get_field(&cfg, jni_str!("smallestScreenWidthDp"), jni_sig!("I"))?.i()? >= 600 {
            // 13 = ActivityInfo.SCREEN_ORIENTATION_FULL_USER
            env.call_method(act, jni_str!("setRequestedOrientation"), jni_sig!("(I)V"), &[jni::JValue::Int(13)])?;
        }
        Ok(())
    });
}

/// Runs `f` with a JNI env and the activity, in a local frame so references never pile up.
pub fn with_env<T>(f: impl FnOnce(&mut Env, &JObject) -> JResult<T>) -> Option<T> {
    let vm = VM.load(Ordering::Acquire);
    if vm == 0 { return None; }
    let vm = unsafe { jni::JavaVM::from_raw(vm as *mut jni::sys::JavaVM) };
    let r: JResult<T> = vm.attach_current_thread(|env| {
        env.with_local_frame(64, |env| {
            let act = unsafe { JObject::from_raw(env, ACT.load(Ordering::Acquire) as jni::sys::jobject) };
            f(env, &act)
        })
    });
    r.map_err(|e| log::warn!("jni: {e}")).ok()
}

fn sdk(env: &mut Env) -> JResult<i32> {
    env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?.i()
}

fn resolver<'a>(env: &mut Env<'a>, act: &JObject) -> JResult<JObject<'a>> {
    env.call_method(act, jni_str!("getContentResolver"), jni_sig!("()Landroid/content/ContentResolver;"), &[])?.l()
}

fn jstr<'a>(env: &mut Env<'a>, s: &str) -> JResult<JObject<'a>> { Ok(env.new_string(s)?.into()) }

fn str_array<'a>(env: &mut Env<'a>, items: &[&str]) -> JResult<JObject<'a>> {
    let arr = env.new_object_array(items.len() as i32, jni_str!("java/lang/String"), JObject::null())?;
    for (i, s) in items.iter().enumerate() {
        let js = env.new_string(*s)?;
        arr.set_element(env, i, &js)?;
    }
    Ok(arr.into())
}

fn item_uri<'a>(env: &mut Env<'a>, it: &Item) -> JResult<JObject<'a>> {
    if let Some(p) = &it.path {
        let f = jstr(env, &format!("file://{p}"))?;
        return env.call_static_method(jni_str!("android/net/Uri"), jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&f)])?.l();
    }
    let base = if it.audio {
        env.get_static_field(jni_str!("android/provider/MediaStore$Audio$Media"), jni_str!("EXTERNAL_CONTENT_URI"), jni_sig!("Landroid/net/Uri;"))?.l()?
    } else if it.video {
        env.get_static_field(jni_str!("android/provider/MediaStore$Video$Media"), jni_str!("EXTERNAL_CONTENT_URI"), jni_sig!("Landroid/net/Uri;"))?.l()?
    } else {
        env.get_static_field(jni_str!("android/provider/MediaStore$Images$Media"), jni_str!("EXTERNAL_CONTENT_URI"), jni_sig!("Landroid/net/Uri;"))?.l()?
    };
    env.call_static_method(jni_str!("android/content/ContentUris"), jni_str!("withAppendedId"), jni_sig!("(Landroid/net/Uri;J)Landroid/net/Uri;"), &[JValue::Object(&base), JValue::Long(it.id)])?.l()
}

fn media_permissions(sdk: i32) -> Vec<&'static str> {
    if sdk >= 34 { vec!["android.permission.READ_MEDIA_IMAGES", "android.permission.READ_MEDIA_VIDEO", "android.permission.READ_MEDIA_VISUAL_USER_SELECTED", "android.permission.READ_MEDIA_AUDIO"] }
    else if sdk >= 33 { vec!["android.permission.READ_MEDIA_IMAGES", "android.permission.READ_MEDIA_VIDEO", "android.permission.READ_MEDIA_AUDIO"] }
    else { vec!["android.permission.READ_EXTERNAL_STORAGE"] }
}

/// Copies a Bitmap's pixels (any config, hardware bitmaps too) into RGBA, scaled to `max`.
fn bitmap_rgba(env: &mut Env, bmp: &JObject, max: u32) -> JResult<Option<Image>> {
    if bmp.is_null() { return Ok(None); }
    let cfg = env.get_static_field(jni_str!("android/graphics/Bitmap$Config"), jni_str!("ARGB_8888"), jni_sig!("Landroid/graphics/Bitmap$Config;"))?.l()?;
    let soft = env.call_method(bmp, jni_str!("copy"), jni_sig!("(Landroid/graphics/Bitmap$Config;Z)Landroid/graphics/Bitmap;"), &[JValue::Object(&cfg), JValue::Bool(false)])?.l()?;
    env.call_method(bmp, jni_str!("recycle"), jni_sig!("()V"), &[])?;
    if soft.is_null() { return Ok(None); }
    let w = env.call_method(&soft, jni_str!("getWidth"), jni_sig!("()I"), &[])?.i()?.max(1) as u32;
    let h = env.call_method(&soft, jni_str!("getHeight"), jni_sig!("()I"), &[])?.i()?.max(1) as u32;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let bb = unsafe { env.new_direct_byte_buffer(buf.as_mut_ptr(), buf.len())? };
    env.call_method(&soft, jni_str!("copyPixelsToBuffer"), jni_sig!("(Ljava/nio/Buffer;)V"), &[JValue::Object(&bb)])?;
    env.call_method(&soft, jni_str!("recycle"), jni_sig!("()V"), &[])?;
    Ok(Some(media::fit(Image { w, h, rgba: buf }, max)))
}

/// Gallery thumbnail or a scaled photo, as MediaStore draws it (EXIF rotation applied).
fn load_scaled(it: &Item, size: u32, max: u32) -> Option<Image> {
    with_env(|env, act| {
        let res = resolver(env, act)?;
        let uri = item_uri(env, it)?;
        // Files we unpacked are decoded directly; thumbnails are only for gallery items.
        let bmp = if it.path.is_none() && sdk(env)? >= 29 {
            let sz = env.new_object(jni_str!("android/util/Size"), jni_sig!("(II)V"), &[JValue::Int(size as i32), JValue::Int(size as i32)])?;
            env.call_method(&res, jni_str!("loadThumbnail"), jni_sig!("(Landroid/net/Uri;Landroid/util/Size;Landroid/os/CancellationSignal;)Landroid/graphics/Bitmap;"), &[JValue::Object(&uri), JValue::Object(&sz), JValue::Object(&JObject::null())])?.l()?
        } else if it.path.is_none() && size <= 512 {
            if it.video {
                env.call_static_method(jni_str!("android/provider/MediaStore$Video$Thumbnails"), jni_str!("getThumbnail"), jni_sig!("(Landroid/content/ContentResolver;JILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;"), &[JValue::Object(&res), JValue::Long(it.id), JValue::Int(1), JValue::Object(&JObject::null())])?.l()?
            } else {
                env.call_static_method(jni_str!("android/provider/MediaStore$Images$Thumbnails"), jni_str!("getThumbnail"), jni_sig!("(Landroid/content/ContentResolver;JILandroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;"), &[JValue::Object(&res), JValue::Long(it.id), JValue::Int(1), JValue::Object(&JObject::null())])?.l()?
            }
        } else {
            // Android 8-9: decode the file with a power-of-two sample size.
            let opts = env.new_object(jni_str!("android/graphics/BitmapFactory$Options"), jni_sig!("()V"), &[])?;
            let mut sample = 1;
            while it.w.max(it.h) / (sample * 2) >= size { sample *= 2; }
            env.set_field(&opts, jni_str!("inSampleSize"), jni_sig!("I"), JValue::Int(sample as i32))?;
            let is = env.call_method(&res, jni_str!("openInputStream"), jni_sig!("(Landroid/net/Uri;)Ljava/io/InputStream;"), &[JValue::Object(&uri)])?.l()?;
            let b = env.call_static_method(jni_str!("android/graphics/BitmapFactory"), jni_str!("decodeStream"), jni_sig!("(Ljava/io/InputStream;Landroid/graphics/Rect;Landroid/graphics/BitmapFactory$Options;)Landroid/graphics/Bitmap;"), &[JValue::Object(&is), JValue::Object(&JObject::null()), JValue::Object(&opts)])?.l()?;
            env.call_method(&is, jni_str!("close"), jni_sig!("()V"), &[])?;
            b
        };
        bitmap_rgba(env, &bmp, max)
    }).flatten()
}

/// Opens a media file for reading; the descriptor is ours to close.
fn open_fd(it: &Item) -> Option<OwnedFd> {
    if let Some(p) = &it.path { return std::fs::File::open(p).ok().map(OwnedFd::from); }
    let fd = with_env(|env, act| {
        let res = resolver(env, act)?;
        let uri = item_uri(env, it)?;
        let mode = jstr(env, "r")?;
        let pfd = env.call_method(&res, jni_str!("openFileDescriptor"), jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"), &[JValue::Object(&uri), JValue::Object(&mode)])?.l()?;
        if pfd.is_null() { return Ok(-1); }
        env.call_method(&pfd, jni_str!("detachFd"), jni_sig!("()I"), &[])?.i()
    })?;
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
}

fn fd_len(fd: &OwnedFd) -> i64 {
    let f = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd.as_raw_fd()) });
    f.metadata().map(|m| m.len() as i64).unwrap_or(i64::MAX)
}

struct Extractor(NonNull<ffi::AMediaExtractor>, #[allow(dead_code)] OwnedFd);

impl Extractor {
    fn open(fd: OwnedFd) -> Option<Self> {
        let ex = NonNull::new(unsafe { ffi::AMediaExtractor_new() })?;
        let len = fd_len(&fd);
        let e = Extractor(ex, fd);
        let st = unsafe { ffi::AMediaExtractor_setDataSourceFd(ex.as_ptr(), e.1.as_raw_fd(), 0, len) };
        (st.0 == 0).then_some(e)
    }
    /// First track whose mime starts with `kind` ("video/" or "audio/").
    fn track(&self, kind: &str) -> Option<(usize, MediaFormat)> {
        let n = unsafe { ffi::AMediaExtractor_getTrackCount(self.0.as_ptr()) };
        for i in 0..n {
            let mut f = unsafe { MediaFormat::from_ptr(NonNull::new(ffi::AMediaExtractor_getTrackFormat(self.0.as_ptr(), i))?) };
            if f.str("mime").is_some_and(|m| m.starts_with(kind)) {
                unsafe { ffi::AMediaExtractor_selectTrack(self.0.as_ptr(), i) };
                return Some((i, f));
            }
        }
        None
    }
    fn seek(&self, us: i64) { unsafe { ffi::AMediaExtractor_seekTo(self.0.as_ptr(), us, ffi::SeekMode::AMEDIAEXTRACTOR_SEEK_PREVIOUS_SYNC) }; }
    fn read(&self, buf: &mut [u8]) -> Option<(usize, i64, u32)> {
        let n = unsafe { ffi::AMediaExtractor_readSampleData(self.0.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        if n < 0 { return None; }
        let t = unsafe { ffi::AMediaExtractor_getSampleTime(self.0.as_ptr()) };
        let fl = unsafe { ffi::AMediaExtractor_getSampleFlags(self.0.as_ptr()) };
        Some((n as usize, t, fl))
    }
    fn advance(&self) -> bool { unsafe { ffi::AMediaExtractor_advance(self.0.as_ptr()) } }
}

impl Drop for Extractor {
    fn drop(&mut self) { unsafe { ffi::AMediaExtractor_delete(self.0.as_ptr()) }; }
}

/// Hardware video decoder for one file, outputting into an ImageReader we read as YUV.
struct Decoder {
    id: i64,
    ex: Extractor,
    codec: MediaCodec,
    /// Surface mode: frames land in an ImageReader. None = buffer mode, YUV read from the codec's output buffers
    /// (fallback for decoders that cannot render into a YUV_420_888 ImageReader).
    reader: Option<ImageReader>,
    rot: i32,
    last: Option<i64>,
    in_eos: bool,
    /// The end-of-stream output came out: no more frames until the next seek.
    done: bool,
    cache: Option<(i64, u32, Image)>,
    /// GPU mode: frames stay in hardware buffers and come out through `hw_out` (zero-copy preview).
    hw: bool,
    hw_out: Option<media::HwFrame>,
    /// Video track length in µs; the container (and MediaStore) duration can run past the last frame.
    end: Option<i64>,
}

impl Decoder {
    fn open(it: &Item, surface: bool, hw: bool) -> Option<Self> {
        let ex = Extractor::open(open_fd(it)?)?;
        let (_, mut fmt) = ex.track("video/")?;
        let mime = fmt.str("mime")?.to_string();
        let (w, h) = (fmt.i32("width")?, fmt.i32("height")?);
        let rot = fmt.i32("rotation-degrees").unwrap_or(0);
        let end = fmt.i64("durationUs").filter(|d| *d > 0);
        let codec = MediaCodec::from_decoder_type(&mime)?;
        let reader = if surface || hw {
            let reader = if hw {
                ImageReader::new_with_usage(w, h, ImageFormat::PRIVATE, ndk::hardware_buffer::HardwareBufferUsage::GPU_SAMPLED_IMAGE, 4).ok()?
            } else {
                ImageReader::new(w, h, ImageFormat::YUV_420_888, 3).ok()?
            };
            let win = reader.window().ok()?;
            codec.configure(&fmt, Some(&win), MediaCodecDirection::Decoder).ok()?;
            Some(reader)
        } else {
            fmt.set_i32("color-format", 0x7F42_0888); // COLOR_FormatYUV420Flexible
            codec.configure(&fmt, None, MediaCodecDirection::Decoder).ok()?;
            None
        };
        codec.start().ok()?;
        Some(Decoder { id: it.id, ex, codec, reader, rot, last: None, in_eos: false, done: false, cache: None, hw, hw_out: None, end })
    }

    fn frame(&mut self, t: f64, max: u32) -> Option<Image> {
        // Never ask past the last video frame (about one frame before the track ends).
        let target = match self.end { Some(e) => ((t * 1e6) as i64).min((e - 50_000).max(0)), None => (t * 1e6) as i64 };
        if let Some((pts, m, img)) = &self.cache {
            if *m == max && (pts - target).abs() < 8_000 { return Some(img.clone()); }
        }
        // A request a little behind the last decoded frame (playback lookahead jitter) is served by
        // decoding on: a seek and flush there stalled playback for a moment every few frames.
        let behind = self.last.is_some_and(|l| target < l - 150_000);
        let far = self.last.map_or(true, |l| target > l + 1_500_000);
        if behind || far {
            self.ex.seek(target);
            let _ = self.codec.flush();
            self.in_eos = false;
            self.done = false;
            self.last = None;
        }
        // Past the last frame the decoder has nothing more to give: keep showing that frame.
        if self.done { return self.cache.as_ref().map(|c| c.2.clone()); }
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            while !self.in_eos {
                let Ok(DequeuedInputBufferResult::Buffer(mut ib)) = self.codec.dequeue_input_buffer(Duration::ZERO) else { break };
                let buf = ib.buffer_mut();
                let slice = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len()) };
                match self.ex.read(slice) {
                    Some((n, pts, _)) => {
                        let _ = self.codec.queue_input_buffer(ib, 0, n, pts.max(0) as u64, 0);
                        self.ex.advance();
                    }
                    None => {
                        let _ = self.codec.queue_input_buffer(ib, 0, 0, 0, ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32);
                        self.in_eos = true;
                    }
                }
            }
            match self.codec.dequeue_output_buffer(Duration::from_millis(10)) {
                Ok(DequeuedOutputBufferInfoResult::Buffer(ob)) => {
                    let pts = ob.info().presentation_time_us();
                    let eos = ob.info().flags() & ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 != 0;
                    let empty = ob.info().size() <= 0;
                    let want = pts >= target - 20_000 || eos;
                    let mut img = None;
                    if want && !empty && self.reader.is_none() {
                        let off = ob.info().offset().max(0) as usize;
                        img = self.convert(ob.buffer().get(off..).unwrap_or(&[]), max);
                    }
                    let _ = self.codec.release_output_buffer(ob, want && !empty && self.reader.is_some());
                    if !empty { self.last = Some(pts); }
                    if want {
                        if !empty {
                            if self.reader.is_some() { img = self.grab(max); }
                            if let Some(img) = img {
                                if !self.hw { self.cache = Some((target, max, img.clone())); }
                                return Some(img);
                            }
                        }
                        if eos { self.done = true; }
                        return self.cache.as_ref().map(|c| c.2.clone());
                    }
                }
                Ok(_) => {}
                Err(e) => { log::warn!("decode: {e:?}"); return None; }
            }
        }
        None
    }

    /// Buffer mode: one decoded frame as NV12 (semi-planar) or I420 (planar), laid out as the output format says.
    fn convert(&self, d: &[u8], max: u32) -> Option<Image> {
        let f = self.codec.output_format();
        let (w, h) = (f.i32("width")?, f.i32("height")?);
        let stride = f.i32("stride").filter(|s| *s >= w).unwrap_or(w) as usize;
        let slice = f.i32("slice-height").filter(|s| *s >= h).unwrap_or(h) as usize;
        let (l, t) = (f.i32("crop-left").unwrap_or(0).max(0) as usize, f.i32("crop-top").unwrap_or(0).max(0) as usize);
        let cw = (f.i32("crop-right").unwrap_or(w - 1) + 1 - l as i32).max(2) as u32;
        let ch = (f.i32("crop-bottom").unwrap_or(h - 1) + 1 - t as i32).max(2) as u32;
        let planar = matches!(f.i32("color-format"), Some(19) | Some(20));
        let y = d.get(t * stride + l..)?;
        let base = stride * slice;
        if planar {
            let cs = stride / 2;
            let co = (t / 2) * cs + l / 2;
            let u = d.get(base + co..)?;
            let v = d.get(base + cs * (slice / 2) + co..)?;
            Some(media::yuv_to_rgba((y, stride), (u, cs, 1), (v, cs, 1), cw, ch, self.rot, max))
        } else {
            let co = (t / 2) * stride + (l / 2) * 2;
            let u = d.get(base + co..)?;
            let v = d.get(base + co + 1..)?;
            Some(media::yuv_to_rgba((y, stride), (u, stride, 2), (v, stride, 2), cw, ch, self.rot, max))
        }
    }

    /// GPU mode: the next frame as a hardware buffer, shown at most `max` pixels on its long side.
    fn frame_hw(&mut self, t: f64, max: u32) -> Option<media::HwFrame> {
        self.hw_out = None;
        self.frame(t, max)?;
        self.hw_out.take()
    }

    fn grab(&mut self, max: u32) -> Option<Image> {
        let reader = self.reader.as_ref()?;
        for _ in 0..100 {
            match reader.acquire_latest_image() {
                Ok(AcquireResult::Image(img)) if self.hw => {
                    let c = img.crop_rect().ok()?;
                    let (cw, ch) = ((c.right - c.left).max(2) as u32, (c.bottom - c.top).max(2) as u32);
                    let (dw, dh) = if self.rot % 180 == 0 { (cw, ch) } else { (ch, cw) };
                    let k = (max as f32 / dw.max(dh) as f32).min(1.0);
                    let (w, h) = (((dw as f32 * k) as u32).max(1), ((dh as f32 * k) as u32).max(1));
                    self.hw_out = Some(media::HwFrame { img, w, h, crop: (c.left, c.top, c.right, c.bottom), rot: self.rot });
                    // Placeholder: the pixels are in `hw_out`.
                    return Some(Image { w, h, rgba: Vec::new() });
                }
                Ok(AcquireResult::Image(img)) => {
                    let crop = img.crop_rect().ok()?;
                    let (l, t) = (crop.left.max(0) as usize, crop.top.max(0) as usize);
                    let (w, h) = ((crop.right - crop.left).max(2) as u32, (crop.bottom - crop.top).max(2) as u32);
                    let (yd, ys) = (img.plane_data(0).ok()?, img.plane_row_stride(0).ok()? as usize);
                    let (ud, us, up) = (img.plane_data(1).ok()?, img.plane_row_stride(1).ok()? as usize, img.plane_pixel_stride(1).ok()? as usize);
                    let (vd, vs, vp) = (img.plane_data(2).ok()?, img.plane_row_stride(2).ok()? as usize, img.plane_pixel_stride(2).ok()? as usize);
                    let yo = (t * ys + l).min(yd.len());
                    let uo = ((t / 2) * us + (l / 2) * up).min(ud.len());
                    let vo = ((t / 2) * vs + (l / 2) * vp).min(vd.len());
                    return Some(media::yuv_to_rgba((&yd[yo..], ys), (&ud[uo..], us, up), (&vd[vo..], vs, vp), w, h, self.rot, max));
                }
                Ok(_) => std::thread::sleep(Duration::from_millis(3)),
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for Decoder {
    fn drop(&mut self) { let _ = self.codec.stop(); }
}

/// `hw`: a second decoder for zero-copy preview frames, so it never fights the CPU one.
pub struct PhoneSource { dec: Option<Decoder>, hw: Option<Decoder>, buffer_mode: bool }

impl PhoneSource {
    pub fn new() -> Self { PhoneSource { dec: None, hw: None, buffer_mode: false } }
}

impl Source for PhoneSource {
    fn has_permission(&mut self) -> bool {
        with_env(|env, act| {
            let v = sdk(env)?;
            for p in media_permissions(v) {
                let s = jstr(env, p)?;
                if env.call_method(act, jni_str!("checkSelfPermission"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&s)])?.i()? == 0 { return Ok(true); }
            }
            Ok(false)
        }).unwrap_or(false)
    }

    fn ask_permission(&mut self) {
        with_env(|env, act| {
            let v = sdk(env)?;
            let arr = str_array(env, &media_permissions(v))?;
            env.call_method(act, jni_str!("requestPermissions"), jni_sig!("([Ljava/lang/String;I)V"), &[JValue::Object(&arr), JValue::Int(7)])?;
            Ok(())
        });
    }

    fn list(&mut self) -> Vec<Item> {
        let q = |with_orientation: bool| with_env(|env, act| {
            let res = resolver(env, act)?;
            let vol = jstr(env, "external")?;
            let uri = env.call_static_method(jni_str!("android/provider/MediaStore$Files"), jni_str!("getContentUri"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&vol)])?.l()?;
            let mut cols = vec!["_id", "media_type", "duration", "width", "height"];
            if with_orientation { cols.push("orientation"); }
            let proj = str_array(env, &cols)?;
            let sel = jstr(env, "media_type=1 OR media_type=3")?;
            let sort = jstr(env, "date_modified DESC")?;
            let cur = env.call_method(&res, jni_str!("query"), jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[JValue::Object(&uri), JValue::Object(&proj), JValue::Object(&sel), JValue::Object(&JObject::null()), JValue::Object(&sort)])?.l()?;
            let mut out = Vec::new();
            if cur.is_null() { return Ok(out); }
            while out.len() < 2000 && env.call_method(&cur, jni_str!("moveToNext"), jni_sig!("()Z"), &[])?.z()? {
                let g = |env: &mut Env, i: i32| -> JResult<i64> { env.call_method(&cur, jni_str!("getLong"), jni_sig!("(I)J"), &[JValue::Int(i)])?.j() };
                let id = g(env, 0)?;
                let video = g(env, 1)? == 3;
                let dur = g(env, 2)? as f64 / 1000.0;
                let (mut w, mut h) = (g(env, 3)?.max(1) as u32, g(env, 4)?.max(1) as u32);
                if with_orientation && matches!(g(env, 5)?.rem_euclid(360), 90 | 270) { std::mem::swap(&mut w, &mut h); }
                if video && dur <= 0.0 { continue; }
                out.push(Item { id, video, dur, w, h, audio: false, path: None });
            }
            env.call_method(&cur, jni_str!("close"), jni_sig!("()V"), &[])?;
            Ok(out)
        });
        q(true).or_else(|| q(false)).unwrap_or_default()
    }

    fn list_audio(&mut self) -> Vec<(Item, String)> {
        let mut out = media::imported_audio(|p| {
            std::fs::File::open(p).ok().map(OwnedFd::from).and_then(Extractor::open).and_then(|ex| ex.track("audio/").and_then(|(_, f)| f.i64("durationUs"))).map(|us| us as f64 / 1e6).unwrap_or(0.0)
        });
        let phone = with_env(|env, act| {
            let res = resolver(env, act)?;
            let uri = env.get_static_field(jni_str!("android/provider/MediaStore$Audio$Media"), jni_str!("EXTERNAL_CONTENT_URI"), jni_sig!("Landroid/net/Uri;"))?.l()?;
            let proj = str_array(env, &["_id", "title", "duration"])?;
            let sel = jstr(env, "duration > 3000")?;
            let sort = jstr(env, "date_added DESC")?;
            let cur = env.call_method(&res, jni_str!("query"), jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[JValue::Object(&uri), JValue::Object(&proj), JValue::Object(&sel), JValue::Object(&JObject::null()), JValue::Object(&sort)])?.l()?;
            let mut v = Vec::new();
            if cur.is_null() { return Ok(v); }
            while v.len() < 300 && env.call_method(&cur, jni_str!("moveToNext"), jni_sig!("()Z"), &[])?.z()? {
                let id = env.call_method(&cur, jni_str!("getLong"), jni_sig!("(I)J"), &[JValue::Int(0)])?.j()?;
                let t = env.call_method(&cur, jni_str!("getString"), jni_sig!("(I)Ljava/lang/String;"), &[JValue::Int(1)])?.l()?;
                let title = if t.is_null() { String::new() } else { env.cast_local::<jni::objects::JString>(t)?.to_string() };
                let dur = env.call_method(&cur, jni_str!("getLong"), jni_sig!("(I)J"), &[JValue::Int(2)])?.j()? as f64 / 1000.0;
                v.push((Item { id, video: false, dur, w: 1, h: 1, audio: true, path: None }, title));
            }
            env.call_method(&cur, jni_str!("close"), jni_sig!("()V"), &[])?;
            Ok(v)
        }).unwrap_or_default();
        out.extend(phone);
        out
    }

    fn thumb(&mut self, item: &Item, size: u32) -> Option<Image> {
        if item.video && item.path.is_some() { return self.frame(item, 0.0, size); }
        load_scaled(item, size * 2, size)
    }

    fn still(&mut self, item: &Item, max: u32) -> Option<Image> {
        if item.video { return self.frame(item, 0.0, max); }
        load_scaled(item, max, max)
    }

    fn frame_hw(&mut self, item: &Item, t: f64, max: u32) -> Option<media::HwFrame> {
        let t = t.min((item.dur - 0.1).max(0.0));
        if self.hw.as_ref().map(|d| d.id) != Some(item.id) {
            self.hw = None;
            self.hw = Decoder::open(item, true, true);
        }
        let f = self.hw.as_mut().and_then(|d| d.frame_hw(t, max));
        if f.is_none() { self.hw = None; }
        f
    }

    fn last_pts(&self, hw: bool) -> Option<f64> {
        (if hw { self.hw.as_ref() } else { self.dec.as_ref() })?.last.map(|p| p as f64 / 1e6)
    }

    fn frame(&mut self, item: &Item, t: f64, max: u32) -> Option<Image> {
        // The last frame starts up to one frame before the duration: never ask beyond it.
        let t = t.min((item.dur - 0.1).max(0.0));
        if self.dec.as_ref().map(|d| d.id) != Some(item.id) {
            self.dec = None;
            self.dec = Decoder::open(item, !self.buffer_mode, false);
        }
        let mut img = self.dec.as_mut().and_then(|d| d.frame(t, max));
        // Near the end a fresh decoder can reach end of stream before any frame it wants: step back once.
        if img.is_none() && t > 0.6 { img = self.dec.as_mut().and_then(|d| d.frame(t - 0.5, max)); }
        if img.is_none() {
            self.dec = None;
            if !self.buffer_mode {
                // This phone's decoder could not fill the ImageReader: read its output buffers instead, from now on.
                log::warn!("video: surface decode gave no frame, switching to buffer mode");
                self.buffer_mode = true;
                self.dec = Decoder::open(item, false, false);
                let img = self.dec.as_mut().and_then(|d| d.frame(t, max));
                if img.is_none() { self.dec = None; }
                return img;
            }
        }
        img
    }
}

/// Decodes the `src_in..src_out` part of a file's first audio track and adds it into the mix at `start`.
fn decode_into(a: &AudioPart, mix: &mut Vec<f32>) {
    let Some(ex) = open_fd(&a.item).and_then(Extractor::open) else { return };
    let Some((_, mut f)) = ex.track("audio/") else { return };
    let Some(mime) = f.str("mime").map(str::to_string) else { return };
    let Some(codec) = MediaCodec::from_decoder_type(&mime) else { return };
    if codec.configure(&f, None, MediaCodecDirection::Decoder).is_err() || codec.start().is_err() { return; }
    let (mut sr, mut ch) = (f.i32("sample-rate").unwrap_or(44_100) as u32, f.i32("channel-count").unwrap_or(2) as usize);
    let (s_in, s_out) = ((a.src_in * 1e6) as i64, (a.src_out * 1e6) as i64);
    ex.seek(s_in);
    let mut in_eos = false;
    // All PCM first, then one resample into the mix: resampling each decoder buffer on its own and
    // placing it by its timestamp left gaps and clicks at every buffer edge.
    let (mut pcm, mut first, mut float) = (Vec::<i16>::new(), None::<i64>, false);
    let deadline = Instant::now() + Duration::from_secs(120);
    while Instant::now() < deadline {
        if !in_eos {
            if let Ok(DequeuedInputBufferResult::Buffer(mut ib)) = codec.dequeue_input_buffer(Duration::from_millis(5)) {
                let buf = ib.buffer_mut();
                let slice = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len()) };
                match ex.read(slice) {
                    Some((n, t, _)) if t < s_out => { let _ = codec.queue_input_buffer(ib, 0, n, t.max(0) as u64, 0); ex.advance(); }
                    _ => { let _ = codec.queue_input_buffer(ib, 0, 0, 0, ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32); in_eos = true; }
                }
            }
        }
        match codec.dequeue_output_buffer(Duration::from_millis(5)) {
            Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => {
                let o = codec.output_format();
                sr = o.i32("sample-rate").unwrap_or(sr as i32) as u32;
                ch = o.i32("channel-count").unwrap_or(ch as i32) as usize;
                float = o.i32("pcm-encoding") == Some(4);
            }
            Ok(DequeuedOutputBufferInfoResult::Buffer(ob)) => {
                let info = *ob.info();
                let eos = info.flags() & ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 != 0;
                let t = info.presentation_time_us();
                if info.size() > 0 && t >= s_in && t < s_out {
                    let off = info.offset().max(0) as usize;
                    let bytes = ob.buffer().get(off..off + info.size() as usize).unwrap_or(&[]);
                    first.get_or_insert(t);
                    if float {
                        pcm.extend(bytes.chunks_exact(4).map(|b| (f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0) * 32767.0) as i16));
                    } else {
                        pcm.extend(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
                    }
                }
                let _ = codec.release_output_buffer(ob, false);
                if eos { break; }
            }
            Ok(_) => {}
            Err(e) => { log::warn!("audio decode: {e:?}"); break; }
        }
    }
    let _ = codec.stop();
    if let Some(t) = first {
        // Trim to the part's length so the next part does not overlap it.
        let keep = (((s_out - t).max(0) as f64 / 1e6) * sr as f64) as usize * ch.max(1);
        pcm.truncate(keep);
        let at = ((a.start + (t - s_in) as f64 / 1e6) * crate::export::MIX_RATE as f64) as usize;
        crate::export::mix_into(mix, at, &pcm, ch, sr);
    }
}

/// Encodes the stereo mix to AAC-LC; returns the track format and the packets.
fn encode_aac(mix: &[f32]) -> Option<(MediaFormat, Vec<(Vec<u8>, i64)>)> {
    let rate = crate::export::MIX_RATE;
    let mut f = MediaFormat::new();
    f.set_str("mime", "audio/mp4a-latm");
    f.set_i32("sample-rate", rate as i32);
    f.set_i32("channel-count", 2);
    f.set_i32("bitrate", 192_000);
    f.set_i32("aac-profile", 2);
    f.set_i32("max-input-size", 16384);
    let codec = MediaCodec::from_encoder_type("audio/mp4a-latm")?;
    codec.configure(&f, None, MediaCodecDirection::Encoder).ok()?;
    codec.start().ok()?;
    let pcm = crate::export::pcm16(mix);
    let (mut pos, mut in_eos) = (0usize, false);
    let (mut fmt, mut out) = (None, Vec::new());
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        if !in_eos {
            if let Ok(DequeuedInputBufferResult::Buffer(mut ib)) = codec.dequeue_input_buffer(Duration::from_millis(5)) {
                let buf = ib.buffer_mut();
                let n = (buf.len() / 4 * 4).min(pcm.len() - pos);
                let pts = (pos / 4) as u64 * 1_000_000 / rate as u64;
                if n == 0 {
                    let _ = codec.queue_input_buffer(ib, 0, 0, pts, ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32);
                    in_eos = true;
                } else {
                    let dst = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, n) };
                    dst.copy_from_slice(&pcm[pos..pos + n]);
                    let _ = codec.queue_input_buffer(ib, 0, n, pts, 0);
                    pos += n;
                }
            }
        }
        match codec.dequeue_output_buffer(Duration::from_millis(5)) {
            Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => fmt = Some(codec.output_format()),
            Ok(DequeuedOutputBufferInfoResult::Buffer(ob)) => {
                let info = *ob.info();
                let eos = info.flags() & ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 != 0;
                let config = info.flags() & ffi::AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG as u32 != 0;
                if info.size() > 0 && !config {
                    let off = info.offset().max(0) as usize;
                    if let Some(b) = ob.buffer().get(off..off + info.size() as usize) { out.push((b.to_vec(), info.presentation_time_us())); }
                }
                let _ = codec.release_output_buffer(ob, false);
                if eos { break; }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = codec.stop();
    Some((fmt?, out))
}

/// H.264 MP4 writer: frames in as RGBA, out to a MediaStore video (Movies/EditFly).
pub struct Mp4Encoder {
    codec: MediaCodec,
    muxer: NonNull<ffi::AMediaMuxer>,
    started: bool,
    vtrack: isize,
    atrack: isize,
    audio_fmt: Option<MediaFormat>,
    /// Encoded AAC packets (data, pts µs) of the mixed sound, written after the video.
    aac: Vec<(Vec<u8>, i64)>,
    w: usize,
    h: usize,
    stride: usize,
    slice: usize,
    planar: bool,
    yuv: Vec<u8>,
    out: Output,
    done: bool,
}

/// Where the file goes: a pending MediaStore entry (Android 10+) or the app's Movies folder.
struct Output { fd: Option<OwnedFd>, uri: Option<jni::objects::Global<JObject<'static>>>, path: Option<String>, name: String, temp: bool }

/// Where an output file goes: the gallery (video or picture), or the app's cache for later use.
#[derive(Clone, Copy, PartialEq)]
pub enum Dest { Video, Picture, Download, Temp }

impl Output {
    fn create(name: &str, dest: Dest) -> Option<Output> {
        let (mime, rel, folder, table) = match dest {
            Dest::Picture => ("image/jpeg", "Pictures/EditFly", "Pictures", jni_str!("android/provider/MediaStore$Images$Media")),
            Dest::Download => ("application/octet-stream", "Download/EditFly", "Download", jni_str!("android/provider/MediaStore$Downloads")),
            _ => ("video/mp4", "Movies/EditFly", "Movies", jni_str!("android/provider/MediaStore$Video$Media")),
        };
        let r = with_env(|env, act| {
            if dest == Dest::Temp {
                let dir = env.call_method(act, jni_str!("getCacheDir"), jni_sig!("()Ljava/io/File;"), &[])?.l()?;
                let p = env.call_method(&dir, jni_str!("getAbsolutePath"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                let p = env.cast_local::<jni::objects::JString>(p)?.to_string();
                return Ok(Some((-1, None, Some(format!("{p}/{name}")))));
            }
            if sdk(env)? >= 29 {
                let res = resolver(env, act)?;
                let values = env.new_object(jni_str!("android/content/ContentValues"), jni_sig!("()V"), &[])?;
                let put = |env: &mut Env, k: &str, v: &str| -> JResult<()> {
                    let (k, v) = (jstr(env, k)?, jstr(env, v)?);
                    env.call_method(&values, jni_str!("put"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[JValue::Object(&k), JValue::Object(&v)])?;
                    Ok(())
                };
                put(env, "_display_name", name)?;
                put(env, "mime_type", mime)?;
                put(env, "relative_path", rel)?;
                let k = jstr(env, "is_pending")?;
                let one = env.call_static_method(jni_str!("java/lang/Integer"), jni_str!("valueOf"), jni_sig!("(I)Ljava/lang/Integer;"), &[JValue::Int(1)])?.l()?;
                env.call_method(&values, jni_str!("put"), jni_sig!("(Ljava/lang/String;Ljava/lang/Integer;)V"), &[JValue::Object(&k), JValue::Object(&one)])?;
                let base = env.get_static_field(table, jni_str!("EXTERNAL_CONTENT_URI"), jni_sig!("Landroid/net/Uri;"))?.l()?;
                let uri = env.call_method(&res, jni_str!("insert"), jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;"), &[JValue::Object(&base), JValue::Object(&values)])?.l()?;
                if uri.is_null() { return Ok(None); }
                let mode = jstr(env, "rw")?;
                let pfd = env.call_method(&res, jni_str!("openFileDescriptor"), jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"), &[JValue::Object(&uri), JValue::Object(&mode)])?.l()?;
                let fd = env.call_method(&pfd, jni_str!("detachFd"), jni_sig!("()I"), &[])?.i()?;
                let g = env.new_global_ref(&uri)?;
                Ok(Some((fd, Some(g), None)))
            } else {
                let movies = jstr(env, folder)?;
                let dir = env.call_method(act, jni_str!("getExternalFilesDir"), jni_sig!("(Ljava/lang/String;)Ljava/io/File;"), &[JValue::Object(&movies)])?.l()?;
                if dir.is_null() { return Ok(None); }
                let p = env.call_method(&dir, jni_str!("getAbsolutePath"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                let p = env.cast_local::<jni::objects::JString>(p)?;
                let p = p.to_string();
                Ok(Some((-1, None, Some(format!("{p}/{name}")))))
            }
        })??;
        let (fd, uri, path) = r;
        let fd = if let Some(p) = &path {
            let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(p).ok()?;
            Some(OwnedFd::from(f))
        } else {
            (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
        };
        Some(Output { fd, uri, path, name: name.to_string(), temp: dest == Dest::Temp })
    }

    /// Makes the finished file visible in the gallery.
    fn publish(&mut self) {
        self.fd = None;
        if self.temp { return; }
        let (uri, path) = (self.uri.take(), self.path.clone());
        with_env(|env, act| {
            if let Some(u) = &uri {
                let res = resolver(env, act)?;
                let values = env.new_object(jni_str!("android/content/ContentValues"), jni_sig!("()V"), &[])?;
                let k = jstr(env, "is_pending")?;
                let zero = env.call_static_method(jni_str!("java/lang/Integer"), jni_str!("valueOf"), jni_sig!("(I)Ljava/lang/Integer;"), &[JValue::Int(0)])?.l()?;
                env.call_method(&values, jni_str!("put"), jni_sig!("(Ljava/lang/String;Ljava/lang/Integer;)V"), &[JValue::Object(&k), JValue::Object(&zero)])?;
                env.call_method(&res, jni_str!("update"), jni_sig!("(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I"), &[JValue::Object(u.as_ref()), JValue::Object(&values), JValue::Object(&JObject::null()), JValue::Object(&JObject::null())])?;
            } else if let Some(p) = &path {
                let arr = str_array(env, &[p.as_str()])?;
                env.call_static_method(jni_str!("android/media/MediaScannerConnection"), jni_str!("scanFile"), jni_sig!("(Landroid/content/Context;[Ljava/lang/String;[Ljava/lang/String;Landroid/media/MediaScannerConnection$OnScanCompletedListener;)V"),
                    &[JValue::Object(act), JValue::Object(&arr), JValue::Object(&JObject::null()), JValue::Object(&JObject::null())])?;
            }
            Ok(())
        });
    }

    /// Removes a half-written file after a failure or cancel.
    fn discard(&mut self) {
        self.fd = None;
        if let Some(u) = self.uri.take() {
            with_env(|env, act| {
                let res = resolver(env, act)?;
                env.call_method(&res, jni_str!("delete"), jni_sig!("(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I"), &[JValue::Object(u.as_ref()), JValue::Object(&JObject::null()), JValue::Object(&JObject::null())])?;
                Ok(())
            });
        }
        if let Some(p) = self.path.take() { let _ = std::fs::remove_file(p); }
    }
}

/// Encoder input stride and slice height, guessed from the input buffer size: the padded sizes
/// encoders use are multiples of 16, 32 or 64. (`AMediaCodec_getInputFormat` needs Android 9.)
fn guess_layout(len: usize, w: usize, h: usize) -> (usize, usize) {
    let al = |v: usize, a: usize| v.div_ceil(a) * a;
    for a in [1, 16, 32, 64, 128] {
        for b in [1, 16, 32, 64] {
            let (st, sl) = (al(w, a), al(h, b));
            if st * sl * 3 / 2 == len { return (st, sl); }
        }
    }
    (w, h)
}

const COLOR_NV12: i32 = 21;
const COLOR_I420: i32 = 19;

impl Mp4Encoder {
    pub fn new(w: u32, h: u32, fps: u32, audio: Vec<AudioPart>, dest: Dest) -> Result<Self, String> {
        let make = |color: i32| -> Option<MediaCodec> {
            let mut f = MediaFormat::new();
            f.set_str("mime", "video/avc");
            f.set_i32("width", w as i32);
            f.set_i32("height", h as i32);
            f.set_i32("color-format", color);
            f.set_i32("bitrate", ((w * h) as f32 * fps as f32 * 0.16).min(80e6) as i32);
            f.set_i32("frame-rate", fps as i32);
            f.set_i32("i-frame-interval", 1);
            let c = MediaCodec::from_encoder_type("video/avc")?;
            c.configure(&f, None, MediaCodecDirection::Encoder).ok()?;
            c.start().ok()?;
            Some(c)
        };
        let (codec, planar) = match make(COLOR_NV12) {
            Some(c) => (c, false),
            None => (make(COLOR_I420).ok_or("Resolusi ini tidak didukung encoder HP")?, true),
        };
        let (stride, slice) = (0usize, 0usize);
        // Every sound (clip audio, songs, any format) is decoded, mixed at 48 kHz stereo and re-encoded as AAC.
        let mut mix = Vec::new();
        for a in &audio { decode_into(a, &mut mix); }
        let (audio_fmt, aac) = if mix.is_empty() { (None, Vec::new()) } else {
            match encode_aac(&mix) { Some((f, p)) => (Some(f), p), None => { log::warn!("export: AAC encoder failed, video without sound"); (None, Vec::new()) } }
        };
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let out = Output::create(&format!("EditFly_{millis}.mp4"), dest).ok_or("Tidak bisa membuat file di galeri")?;
        let fd = out.fd.as_ref().ok_or("Tidak bisa membuat file di galeri")?.as_raw_fd();
        let muxer = NonNull::new(unsafe { ffi::AMediaMuxer_new(fd, ffi::OutputFormat::AMEDIAMUXER_OUTPUT_FORMAT_MPEG_4) }).ok_or("Muxer gagal")?;
        Ok(Mp4Encoder {
            codec, muxer, started: false, vtrack: -1, atrack: -1, audio_fmt, aac,
            w: w as usize, h: h as usize, stride, slice, planar, yuv: Vec::new(), out, done: false,
        })
    }

    fn drain(&mut self, until_eos: bool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if Instant::now() > deadline { return Err("Encoder macet".into()); }
            match self.codec.dequeue_output_buffer(Duration::from_millis(if until_eos { 10 } else { 0 })) {
                Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => {
                    let f = self.codec.output_format();
                    self.vtrack = unsafe { ffi::AMediaMuxer_addTrack(self.muxer.as_ptr(), f.as_ptr()) };
                    if let Some(a) = &self.audio_fmt {
                        self.atrack = unsafe { ffi::AMediaMuxer_addTrack(self.muxer.as_ptr(), a.as_ptr()) };
                    }
                    if self.vtrack < 0 || unsafe { ffi::AMediaMuxer_start(self.muxer.as_ptr()) }.0 != 0 { return Err("Muxer gagal".into()); }
                    self.started = true;
                }
                Ok(DequeuedOutputBufferInfoResult::Buffer(ob)) => {
                    let info = *ob.info();
                    let flags = info.flags();
                    let config = flags & ffi::AMEDIACODEC_BUFFER_FLAG_CODEC_CONFIG as u32 != 0;
                    if self.started && !config && info.size() > 0 {
                        let raw = ffi::AMediaCodecBufferInfo { offset: 0, size: info.size(), presentationTimeUs: info.presentation_time_us(), flags };
                        let data = ob.buffer();
                        unsafe { ffi::AMediaMuxer_writeSampleData(self.muxer.as_ptr(), self.vtrack as usize, data.as_ptr(), &raw) };
                    }
                    let _ = self.codec.release_output_buffer(ob, false);
                    if flags & ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 != 0 { return Ok(()); }
                }
                Ok(DequeuedOutputBufferInfoResult::TryAgainLater) => if !until_eos { return Ok(()); },
                Ok(_) => {}
                Err(e) => return Err(format!("Encoder: {e:?}")),
            }
        }
    }

    /// Queues one frame (`rgba`) or, with None, the end of stream.
    fn input(&mut self, rgba: Option<&[u8]>, pts: i64) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.codec.dequeue_input_buffer(Duration::from_millis(20)) {
                Ok(DequeuedInputBufferResult::Buffer(mut ib)) => {
                    let buf = ib.buffer_mut();
                    let mut n = 0;
                    if let Some(px) = rgba {
                        if self.stride == 0 {
                            (self.stride, self.slice) = guess_layout(buf.len(), self.w, self.h);
                            self.yuv = vec![0; self.stride * self.slice * 3 / 2];
                        }
                        media::rgba_to_yuv(px, self.w, self.h, self.stride, self.slice, self.planar, &mut self.yuv);
                        n = self.yuv.len().min(buf.len());
                        unsafe { std::ptr::copy_nonoverlapping(self.yuv.as_ptr(), buf.as_mut_ptr() as *mut u8, n) };
                    }
                    let flags = if rgba.is_none() { ffi::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 } else { 0 };
                    return self.codec.queue_input_buffer(ib, 0, n, pts.max(0) as u64, flags).map_err(|e| format!("Encoder: {e:?}"));
                }
                Ok(DequeuedInputBufferResult::TryAgainLater) => {
                    self.drain(false)?;
                    if Instant::now() > deadline { return Err("Encoder macet".into()); }
                }
                Err(e) => return Err(format!("Encoder: {e:?}")),
            }
        }
    }

    fn write_audio(&mut self) {
        if self.atrack < 0 { return; }
        for (data, pts) in std::mem::take(&mut self.aac) {
            let info = ffi::AMediaCodecBufferInfo { offset: 0, size: data.len() as i32, presentationTimeUs: pts, flags: 1 };
            unsafe { ffi::AMediaMuxer_writeSampleData(self.muxer.as_ptr(), self.atrack as usize, data.as_ptr(), &info) };
        }
    }
}

impl Encoder for Mp4Encoder {
    fn push(&mut self, rgba: &[u8], pts: i64) -> Result<(), String> {
        self.input(Some(rgba), pts)?;
        self.drain(false)
    }

    fn finish(mut self: Box<Self>) -> Result<String, String> {
        self.input(None, 0)?;
        self.drain(true)?;
        if !self.started { return Err("Encoder tidak menghasilkan video".into()); }
        self.write_audio();
        unsafe { ffi::AMediaMuxer_stop(self.muxer.as_ptr()) };
        self.done = true;
        self.out.publish();
        if self.out.temp { return self.out.path.clone().ok_or_else(|| "Muxer gagal".to_string()); }
        Ok(format!("Movies/EditFly/{}", self.out.name))
    }
}

impl Drop for Mp4Encoder {
    fn drop(&mut self) {
        let _ = self.codec.stop();
        unsafe { ffi::AMediaMuxer_delete(self.muxer.as_ptr()) };
        if !self.done { self.out.discard(); }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout_guess() {
        assert_eq!(super::guess_layout(1080 * 1920 * 3 / 2, 1080, 1920), (1080, 1920));
        assert_eq!(super::guess_layout(1088 * 1920 * 3 / 2, 1080, 1920), (1088, 1920));
        assert_eq!(super::guess_layout(1280 * 736 * 3 / 2, 1280, 720), (1280, 736));
    }
}

/// Draws centred lines of text with the phone's own fonts (all scripts, colour emoji) into straight RGBA.
pub fn draw_text(text: &str, px: f32, bold: bool, color: u32) -> Option<Image> {
    with_env(|env, _| {
        let paint = env.new_object(jni_str!("android/graphics/Paint"), jni_sig!("(I)V"), &[JValue::Int(1)])?; // ANTI_ALIAS_FLAG
        env.call_method(&paint, jni_str!("setTextSize"), jni_sig!("(F)V"), &[JValue::Float(px)])?;
        env.call_method(&paint, jni_str!("setColor"), jni_sig!("(I)V"), &[JValue::Int((0xFF00_0000 | (color & 0xFFFFFF)) as i32)])?;
        let tf = env.get_static_field(jni_str!("android/graphics/Typeface"), if bold { jni_str!("DEFAULT_BOLD") } else { jni_str!("DEFAULT") }, jni_sig!("Landroid/graphics/Typeface;"))?.l()?;
        env.call_method(&paint, jni_str!("setTypeface"), jni_sig!("(Landroid/graphics/Typeface;)Landroid/graphics/Typeface;"), &[JValue::Object(&tf)])?;
        let fm = env.call_method(&paint, jni_str!("getFontMetrics"), jni_sig!("()Landroid/graphics/Paint$FontMetrics;"), &[])?.l()?;
        let ascent = env.get_field(&fm, jni_str!("ascent"), jni_sig!("F"))?.f()?;
        let descent = env.get_field(&fm, jni_str!("descent"), jni_sig!("F"))?.f()?;
        let line_h = (descent - ascent) * 1.1;
        let lines: Vec<&str> = text.split('\n').collect();
        let mut widths = Vec::new();
        for l in &lines {
            let s = jstr(env, l)?;
            widths.push(env.call_method(&paint, jni_str!("measureText"), jni_sig!("(Ljava/lang/String;)F"), &[JValue::Object(&s)])?.f()?);
        }
        let w = (widths.iter().cloned().fold(1.0, f32::max).ceil() as i32 + 2).min(4096);
        let h = ((line_h * lines.len() as f32).ceil() as i32 + 2).min(4096);
        let cfg = env.get_static_field(jni_str!("android/graphics/Bitmap$Config"), jni_str!("ARGB_8888"), jni_sig!("Landroid/graphics/Bitmap$Config;"))?.l()?;
        let bmp = env.call_static_method(jni_str!("android/graphics/Bitmap"), jni_str!("createBitmap"), jni_sig!("(IILandroid/graphics/Bitmap$Config;)Landroid/graphics/Bitmap;"), &[JValue::Int(w), JValue::Int(h), JValue::Object(&cfg)])?.l()?;
        let canvas = env.new_object(jni_str!("android/graphics/Canvas"), jni_sig!("(Landroid/graphics/Bitmap;)V"), &[JValue::Object(&bmp)])?;
        for (i, l) in lines.iter().enumerate() {
            let s = jstr(env, l)?;
            let x = (w as f32 - widths[i]) / 2.0;
            let y = 1.0 - ascent + i as f32 * line_h;
            env.call_method(&canvas, jni_str!("drawText"), jni_sig!("(Ljava/lang/String;FFLandroid/graphics/Paint;)V"), &[JValue::Object(&s), JValue::Float(x), JValue::Float(y), JValue::Object(&paint)])?;
        }
        let mut img = bitmap_rgba(env, &bmp, 4096)?;
        // Android bitmaps are premultiplied; the compositor wants straight alpha.
        if let Some(im) = img.as_mut() {
            for p in im.rgba.chunks_mut(4) {
                let a = p[3] as f32 / 255.0;
                if a > 0.0 && a < 1.0 { for k in 0..3 { p[k] = (p[k] as f32 / a).min(255.0) as u8; } }
            }
        }
        Ok(img)
    }).flatten()
}

/// Saves a finished JPEG (photo or Live Photo) to Pictures/EditFly and returns where it went.
pub fn save_picture(name: &str, bytes: &[u8]) -> Result<String, String> { save_file(name, bytes, Dest::Picture) }

/// Writes `bytes` to the gallery (pictures) or Download/EditFly and returns the shown path.
pub fn save_file(name: &str, bytes: &[u8], dest: Dest) -> Result<String, String> {
    use std::io::Write;
    let mut out = Output::create(name, dest).ok_or("Tidak bisa membuat file di galeri")?;
    let fd = out.fd.take().ok_or("Tidak bisa membuat file di galeri")?;
    let mut f = std::fs::File::from(fd);
    if f.write_all(bytes).and_then(|_| f.flush()).is_err() { out.discard(); return Err("Tidak bisa membuat file di galeri".into()); }
    drop(f);
    out.publish();
    Ok(format!("{}/EditFly/{name}", if dest == Dest::Download { "Download" } else { "Pictures" }))
}

/// The whole file behind a gallery item (for packing into a `.preset`).
pub fn read_item(it: &Item) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::from(open_fd(it)?);
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// The file EditFly was opened with ("Open with", "Share" or the Import picker), read at start and
/// on every window focus: `.preset`, `.efek` or a song. The intent is cleared so it is not imported twice.
pub fn launch_file() -> Option<(String, Vec<u8>)> {
    use std::io::Read;
    let r = with_env(|env, act| {
        let intent = env.call_method(act, jni_str!("getIntent"), jni_sig!("()Landroid/content/Intent;"), &[])?.l()?;
        if intent.is_null() { return Ok(None); }
        let mut uri = env.call_method(&intent, jni_str!("getData"), jni_sig!("()Landroid/net/Uri;"), &[])?.l()?;
        if uri.is_null() {
            let k = jstr(env, "android.intent.extra.STREAM")?;
            uri = env.call_method(&intent, jni_str!("getParcelableExtra"), jni_sig!("(Ljava/lang/String;)Landroid/os/Parcelable;"), &[JValue::Object(&k)])?.l()?;
        }
        if uri.is_null() { return Ok(None); }
        let name = env.call_method(&uri, jni_str!("getLastPathSegment"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let name = if name.is_null() { String::new() } else { env.cast_local::<jni::objects::JString>(name)?.to_string() };
        let res = resolver(env, act)?;
        let mode = jstr(env, "r")?;
        let pfd = env.call_method(&res, jni_str!("openFileDescriptor"), jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"), &[JValue::Object(&uri), JValue::Object(&mode)])?.l()?;
        if pfd.is_null() { return Ok(None); }
        let fd = env.call_method(&pfd, jni_str!("detachFd"), jni_sig!("()I"), &[])?.i()?;
        let empty = env.new_object(jni_str!("android/content/Intent"), jni_sig!("()V"), &[])?;
        env.call_method(act, jni_str!("setIntent"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&empty)])?;
        Ok(Some((name, fd)))
    }).flatten()?;
    let mut f = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(r.1) });
    let mut v = Vec::new();
    // shortcut: whole file in memory (presets are capped at ~200 MB of media), stream it if that hurts.
    f.by_ref().take(260 * 1024 * 1024).read_to_end(&mut v).ok()?;
    Some((r.0, v))
}

/// Opens the system file picker (MainActivity.pickFile); the result arrives through launch_file on focus.
pub fn pick_file() -> bool {
    with_env(|env, act| { env.call_method(act, jni_str!("pickFile"), jni_sig!("()V"), &[])?; Ok(()) }).is_some()
}

/// Editor preview sound: one prepared `android.media.MediaPlayer` per source file, so switching clips
/// does not wait for a prepare. Channel 0 is the clip under the playhead, then one channel per audio track.
/// With no surface set, MediaPlayer opens no video decoder, so it never competes with the preview.
#[derive(Default)]
pub struct PreviewAudio {
    players: Vec<(String, jni::objects::Global<JObject<'static>>)>,
    active: Vec<Option<usize>>,
    sync: Vec<f64>,
}

/// One player per channel and file, so two tracks of the same song can sound at once.
fn player_key(ch: usize, it: &Item) -> String { format!("{ch}|{}|{}", it.id, it.path.as_deref().unwrap_or("")) }

impl PreviewAudio {
    /// `want[ch]`: the source and its time in seconds that should sound now. `now` is a clock in seconds.
    pub fn tick(&mut self, want: Vec<Option<(Item, f64)>>, playing: bool, now: f64) {
        // Tracks removed since the last tick: silence their channels.
        for ch in want.len()..self.active.len() { if let Some(i) = self.active[ch].take() { self.call(i, "pause"); } }
        if self.active.len() < want.len() { self.active.resize(want.len(), None); self.sync.resize(want.len(), 0.0); }
        for (ch, w) in want.into_iter().enumerate() {
            let Some((item, at)) = w.filter(|_| playing) else {
                if let Some(i) = self.active[ch].take() { self.call(i, "pause"); }
                continue;
            };
            let k = player_key(ch, &item);
            let i = match self.players.iter().position(|p| p.0 == k) {
                Some(i) => i,
                None => match new_player(&item) {
                    Some(g) => { self.players.push((k, g)); self.players.len() - 1 }
                    None => { self.active[ch] = None; continue; }
                },
            };
            if self.active[ch] != Some(i) {
                if let Some(o) = self.active[ch].take() { self.call(o, "pause"); }
                self.start(i, at);
                self.active[ch] = Some(i);
                self.sync[ch] = now;
            } else if now - self.sync[ch] > 0.5 {
                // Keep the sound on the picture after scrubbing, trims and frame drops.
                self.sync[ch] = now;
                if self.position(i).is_some_and(|p| (p - at).abs() > 0.3) { self.start(i, at); }
            }
        }
    }

    /// Releases every player (editor closed or app in the background).
    pub fn stop(&mut self) {
        for (_, g) in self.players.drain(..) {
            with_env(|env, _| { env.call_method(g.as_ref(), jni_str!("release"), jni_sig!("()V"), &[])?; Ok(()) });
        }
        self.active.clear();
        self.sync.clear();
    }

    fn call(&self, i: usize, m: &str) {
        let g = &self.players[i].1;
        with_env(|env, _| {
            let r = match m { "pause" => env.call_method(g.as_ref(), jni_str!("pause"), jni_sig!("()V"), &[]), _ => env.call_method(g.as_ref(), jni_str!("start"), jni_sig!("()V"), &[]) };
            if r.is_err() { let _ = env.exception_clear(); }
            Ok(())
        });
    }

    fn start(&self, i: usize, at: f64) {
        let g = &self.players[i].1;
        with_env(|env, _| {
            // SEEK_CLOSEST (3): land on the exact sample, not the previous sync frame.
            let r = env.call_method(g.as_ref(), jni_str!("seekTo"), jni_sig!("(JI)V"), &[JValue::Long((at.max(0.0) * 1000.0) as i64), JValue::Int(3)])
                .and_then(|_| env.call_method(g.as_ref(), jni_str!("start"), jni_sig!("()V"), &[]));
            if r.is_err() { let _ = env.exception_clear(); }
            Ok(())
        });
    }

    fn position(&self, i: usize) -> Option<f64> {
        let g = &self.players[i].1;
        with_env(|env, _| Ok(env.call_method(g.as_ref(), jni_str!("getCurrentPosition"), jni_sig!("()I"), &[])?.i()? as f64 / 1000.0))
    }
}

impl Drop for PreviewAudio { fn drop(&mut self) { self.stop(); } }

/// A prepared MediaPlayer reading `it` (None when the file has no playable sound).
fn new_player(it: &Item) -> Option<jni::objects::Global<JObject<'static>>> {
    let fd = open_fd(it)?;
    with_env(|env, _| {
        let pfd = env.call_static_method(jni_str!("android/os/ParcelFileDescriptor"), jni_str!("adoptFd"), jni_sig!("(I)Landroid/os/ParcelFileDescriptor;"), &[JValue::Int(fd.into_raw_fd())])?.l()?;
        let jfd = env.call_method(&pfd, jni_str!("getFileDescriptor"), jni_sig!("()Ljava/io/FileDescriptor;"), &[])?.l()?;
        let mp = env.new_object(jni_str!("android/media/MediaPlayer"), jni_sig!("()V"), &[])?;
        // MediaPlayer duplicates the descriptor, so ours closes right after.
        let ok = env.call_method(&mp, jni_str!("setDataSource"), jni_sig!("(Ljava/io/FileDescriptor;)V"), &[JValue::Object(&jfd)])
            .and_then(|_| env.call_method(&mp, jni_str!("prepare"), jni_sig!("()V"), &[]));
        let _ = env.exception_clear();
        let _ = env.call_method(&pfd, jni_str!("close"), jni_sig!("()V"), &[]);
        let _ = env.exception_clear();
        if ok.is_err() {
            let _ = env.call_method(&mp, jni_str!("release"), jni_sig!("()V"), &[]);
            let _ = env.exception_clear();
            return Ok(None);
        }
        Ok(Some(env.new_global_ref(&mp)?))
    }).flatten()
}

/// Height of the soft keyboard in pixels (0 when hidden).
pub fn ime_height() -> i32 {
    with_env(|env, act| {
        if sdk(env)? < 30 { return Ok(0); }
        let win = env.call_method(act, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
        let decor = env.call_method(&win, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
        let ins = env.call_method(&decor, jni_str!("getRootWindowInsets"), jni_sig!("()Landroid/view/WindowInsets;"), &[])?.l()?;
        if ins.is_null() { return Ok(0); }
        let ime = env.call_static_method(jni_str!("android/view/WindowInsets$Type"), jni_str!("ime"), jni_sig!("()I"), &[])?.i()?;
        let i = env.call_method(&ins, jni_str!("getInsets"), jni_sig!("(I)Landroid/graphics/Insets;"), &[JValue::Int(ime)])?.l()?;
        env.get_field(&i, jni_str!("bottom"), jni_sig!("I"))?.i()
    }).unwrap_or(0)
}

/// Downloads a small file through MainActivity.downloadBytes (blocking).
pub fn http_bytes(url: &str) -> Option<Vec<u8>> {
    with_env(|env, act| {
        let u = jstr(env, url)?;
        let r = env.call_method(act, jni_str!("downloadBytes"), jni_sig!("(Ljava/lang/String;)[B"), &[JValue::Object(&u)])?.l()?;
        if r.is_null() { return Ok(None); }
        let arr = env.cast_local::<jni::objects::JByteArray>(r)?;
        Ok(Some(env.convert_byte_array(&arr)?))
    }).flatten()
}

/// HTTPS GET through HttpURLConnection: (status, body). Body is empty unless the status is 200.
pub fn http_get(url: &str) -> Option<(i32, String)> {
    with_env(|env, _| {
        let u = jstr(env, url)?;
        let url_obj = env.new_object(jni_str!("java/net/URL"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&u)])?;
        let conn = env.call_method(&url_obj, jni_str!("openConnection"), jni_sig!("()Ljava/net/URLConnection;"), &[])?.l()?;
        env.call_method(&conn, jni_str!("setConnectTimeout"), jni_sig!("(I)V"), &[JValue::Int(10_000)])?;
        env.call_method(&conn, jni_str!("setReadTimeout"), jni_sig!("(I)V"), &[JValue::Int(10_000)])?;
        let (k, v) = (jstr(env, "Accept")?, jstr(env, "application/vnd.github+json")?);
        env.call_method(&conn, jni_str!("setRequestProperty"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[JValue::Object(&k), JValue::Object(&v)])?;
        let code = env.call_method(&conn, jni_str!("getResponseCode"), jni_sig!("()I"), &[])?.i()?;
        if code != 200 { return Ok((code, String::new())); }
        let input = env.call_method(&conn, jni_str!("getInputStream"), jni_sig!("()Ljava/io/InputStream;"), &[])?.l()?;
        let utf8 = jstr(env, "UTF-8")?;
        let sc = env.new_object(jni_str!("java/util/Scanner"), jni_sig!("(Ljava/io/InputStream;Ljava/lang/String;)V"), &[JValue::Object(&input), JValue::Object(&utf8)])?;
        let delim = jstr(env, "\\A")?;
        let sc = env.call_method(&sc, jni_str!("useDelimiter"), jni_sig!("(Ljava/lang/String;)Ljava/util/Scanner;"), &[JValue::Object(&delim)])?.l()?;
        let has = env.call_method(&sc, jni_str!("hasNext"), jni_sig!("()Z"), &[])?.z()?;
        let body = if has { let s = env.call_method(&sc, jni_str!("next"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?; env.cast_local::<jni::objects::JString>(s)?.to_string() } else { String::new() };
        Ok((code, body))
    })
}

/// Opens a web page in the phone's browser.
pub fn open_url(url: &str) {
    with_env(|env, act| {
        let s = jstr(env, url)?;
        let uri = env.call_static_method(jni_str!("android/net/Uri"), jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&s)])?.l()?;
        let action = jstr(env, "android.intent.action.VIEW")?;
        let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"), &[JValue::Object(&action), JValue::Object(&uri)])?;
        env.call_method(act, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
        Ok(())
    });
}
