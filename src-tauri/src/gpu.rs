#[cfg(windows)]
mod platform {
    use std::collections::HashMap;
    use std::ffi::CStr;
    use std::ptr::null_mut;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Performance::*;

    struct Query {
        handle: PDH_HQUERY,
        counter: PDH_HCOUNTER,
    }

    // PDH queries may be used from different threads. Access here is serialized.
    unsafe impl Send for Query {}

    impl Drop for Query {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.handle) };
        }
    }

    impl Query {
        fn open() -> Option<Self> {
            let mut handle = null_mut();
            if unsafe { PdhOpenQueryA(std::ptr::null(), 0, &mut handle) } != 0 {
                return None;
            }
            let mut query = Self {
                handle,
                counter: null_mut(),
            };
            let path = cr"\GPU Engine(*)\Utilization Percentage";
            let status = unsafe {
                PdhAddEnglishCounterA(handle, path.as_ptr().cast(), 0, &mut query.counter)
            };
            (status == 0).then_some(query)
        }

        fn sample(&self) -> bool {
            unsafe { PdhCollectQueryData(self.handle) == 0 }
        }

        fn value(&self) -> Option<f64> {
            let (mut bytes, mut count) = (0, 0);
            let format = PDH_FMT_DOUBLE;
            let status = unsafe {
                PdhGetFormattedCounterArrayA(
                    self.counter,
                    format,
                    &mut bytes,
                    &mut count,
                    null_mut(),
                )
            };
            if status != PDH_MORE_DATA || bytes == 0 {
                return None;
            }
            let mut buffer = vec![0_u64; (bytes as usize).div_ceil(size_of::<u64>())];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_A>();
            if unsafe {
                PdhGetFormattedCounterArrayA(self.counter, format, &mut bytes, &mut count, items)
            } != 0
            {
                return None;
            }
            let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
            let mut engines = HashMap::<&[u8], f64>::new();
            for item in items {
                if item.szName.is_null()
                    || !matches!(
                        item.FmtValue.CStatus,
                        PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                    )
                {
                    continue;
                }
                let name = unsafe { CStr::from_ptr(item.szName.cast()).to_bytes() };
                let Some(luid) = name.windows(5).position(|part| part == b"luid_") else {
                    continue;
                };
                let engine = &name[luid..];
                let engine = engine.split(|b| *b == b'#').next().unwrap_or(engine);
                let value = unsafe { item.FmtValue.Anonymous.doubleValue };
                if value.is_finite() {
                    *engines.entry(engine).or_default() += value.max(0.0);
                }
            }
            engines.into_values().reduce(f64::max).map(|p| p.min(100.0))
        }
    }

    type Sample = (Instant, Option<Query>, Option<f64>);
    static LAST: Mutex<Option<Sample>> = Mutex::new(None);

    pub fn percent() -> Option<f64> {
        let now = Instant::now();
        let mut last = LAST.lock().ok()?;
        if let Some((at, query, value)) = last.as_mut() {
            if now.duration_since(*at) < Duration::from_millis(500) {
                return *value;
            }
            if now.duration_since(*at) < Duration::from_secs(10) {
                let query = query.as_ref()?;
                *at = now;
                *value = query.sample().then(|| query.value()).flatten();
                return *value;
            }
        }
        let query = Query::open().filter(Query::sample);
        *last = Some((now, query, None));
        None
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{c_char, c_void};

    type Object = u32;
    type Cf = *const c_void;

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> Cf;
        fn IOServiceGetMatchingServices(port: u32, matching: Cf, iterator: *mut Object) -> i32;
        fn IOIteratorNext(iterator: Object) -> Object;
        fn IOObjectRelease(object: Object) -> i32;
        fn IORegistryEntryCreateCFProperty(
            entry: Object,
            key: Cf,
            allocator: Cf,
            options: u32,
        ) -> Cf;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(allocator: Cf, string: *const c_char, encoding: u32) -> Cf;
        fn CFRelease(value: Cf);
        fn CFGetTypeID(value: Cf) -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFDictionaryGetValue(dictionary: Cf, key: Cf) -> Cf;
        fn CFNumberGetValue(number: Cf, kind: isize, value: *mut c_void) -> u8;
    }

    struct Owned(Cf);

    impl Owned {
        fn key(name: &std::ffi::CStr) -> Option<Self> {
            const UTF8: u32 = 0x0800_0100;
            let key = unsafe { CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), UTF8) };
            (!key.is_null()).then_some(Self(key))
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    pub fn percent() -> Option<f64> {
        let stats_key = Owned::key(c"PerformanceStatistics")?;
        let device = Owned::key(c"Device Utilization %")?;
        let activity = Owned::key(c"GPU Activity(%)")?;
        let mut iterator = 0;
        let mut peak: Option<f64> = None;
        unsafe {
            let matching = IOServiceMatching(c"IOAccelerator".as_ptr());
            if matching.is_null() || IOServiceGetMatchingServices(0, matching, &mut iterator) != 0 {
                return None;
            }
            loop {
                let entry = IOIteratorNext(iterator);
                if entry == 0 {
                    break;
                }
                let stats = Owned(IORegistryEntryCreateCFProperty(
                    entry,
                    stats_key.0,
                    std::ptr::null(),
                    0,
                ));
                IOObjectRelease(entry);
                if stats.0.is_null() || CFGetTypeID(stats.0) != CFDictionaryGetTypeID() {
                    continue;
                }
                for key in [&device, &activity] {
                    let number = CFDictionaryGetValue(stats.0, key.0);
                    let mut value = 0.0_f64;
                    if !number.is_null()
                        && CFGetTypeID(number) == CFNumberGetTypeID()
                        && CFNumberGetValue(number, 6, (&raw mut value).cast()) != 0
                        && value.is_finite()
                    {
                        peak = Some(peak.unwrap_or(0.0).max(value.clamp(0.0, 100.0)));
                        break;
                    }
                }
            }
            IOObjectRelease(iterator);
        }
        peak
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn percent() -> Option<f64> {
        None
    }
}

pub use platform::percent;
