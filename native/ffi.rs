//! C ABI for the Windows host. One SafeHandle owns each engine. The host
//! serializes calls and pins slices for the duration of a call only.
use crate::lighting::{slot, Effect, Segment};
use crate::music::{brightness, Engine, Frame, Settings};

#[no_mangle]
extern "C" fn clevo_slot(rgb: u32, index: u32) -> u32 {
    slot(rgb, index)
}

#[no_mangle]
unsafe extern "C" fn clevo_render(
    effect: &Effect,
    data: *const Segment,
    len: u32,
    elapsed: f64,
    utc: f64,
    brightness: u32,
) -> u32 {
    let items = if len == 0 {
        &[]
    } else {
        // SAFETY: pinned Segment[] from LightingFrameGenerator, length in elements.
        unsafe { std::slice::from_raw_parts(data, len as usize) }
    };
    effect.render(items, elapsed, utc, brightness)
}

#[no_mangle]
extern "C" fn clevo_new() -> *mut Engine {
    Box::into_raw(Box::default())
}

#[no_mangle]
unsafe extern "C" fn clevo_free(engine: *mut Engine) {
    // SAFETY: SafeHandle releases the pointer returned by clevo_new exactly once.
    unsafe {
        drop(Box::from_raw(engine));
    }
}

#[no_mangle]
extern "C" fn clevo_reset(engine: &mut Engine) {
    *engine = Engine::default();
}

#[no_mangle]
unsafe extern "C" fn clevo_feed(
    engine: &mut Engine,
    s: &Settings,
    data: *const f32,
    len: u32,
    rate: u32,
) {
    if len > 0 {
        // SAFETY: caller pins len contiguous mono f32 samples.
        engine.feed(
            unsafe { std::slice::from_raw_parts(data, len as usize) },
            rate,
            s,
        );
    }
}

#[no_mangle]
extern "C" fn clevo_tick(
    engine: &mut Engine,
    s: &Settings,
    peak: f64,
    volume: f64,
    colors: u32,
    dt: f64,
    out: &mut Frame,
) {
    *out = engine.tick(s, (peak >= 0.).then_some(peak), volume, colors, dt);
}

#[no_mangle]
extern "C" fn clevo_brightness(envelope: f64, colors: u32, base: u32, peak: u32) -> u32 {
    brightness(envelope, colors == 1, base, peak)
}

#[no_mangle]
extern "C" fn clevo_adaptive_color(engine: &Engine, rgb: u32, spectrum_colors: u32) -> u32 {
    engine.adaptive_color(rgb, spectrum_colors != 0)
}

#[no_mangle]
unsafe extern "C" fn clevo_voice_feed(
    engine: &mut Engine,
    data: *const f32,
    len: u32,
    rate: u32,
) -> f64 {
    if len == 0 {
        return 0.;
    }
    // SAFETY: the caller pins len mono samples for this call.
    engine.analyze_voice(
        unsafe { std::slice::from_raw_parts(data, len as usize) },
        rate,
    )
}

#[no_mangle]
extern "C" fn clevo_set_voice(engine: &mut Engine, level: f64) {
    engine.set_voice(level);
}

#[no_mangle]
extern "C" fn clevo_music_percent(envelope: f64, base: u32, peak: u32) -> f64 {
    crate::music::music_percent(envelope, false, base, peak)
}
