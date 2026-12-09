//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_on(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// LuciaCNF: a switch that is off unless set to `1`, `on`, `true` or `yes`
/// (larpcity/larp#1959's, measured A/B on the fork before it is a default).
pub(crate) fn env_opt_in(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = std::env::var(var)
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"));
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// Whether a flag's value leaves its optimization on: unset, or anything but
/// `0` / `off`. The value is trimmed first: `set LARP_OPT_COPY_BATCH=0 ` in a
/// `.cmd` keeps the space, and the switch must still turn the path off.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

#[inline]
pub(crate) fn opt_skip_untouched_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_SKIP_UNTOUCHED_LISTS",
        "skip submitting untouched title command lists",
    )
}

#[inline]
pub(crate) fn opt_early_copy_flush() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(
        &ON,
        "LARP_EARLY_COPY_FLUSH",
        "early copy-queue submission & immediate copy_fence signal",
    )
}

#[inline]
pub(crate) fn opt_async_submit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(
        &ON,
        "LARP_ASYNC_SUBMIT",
        "async strict-FIFO larp-queue submission worker",
    )
}

/// larpcity/larp#3900: a written buffer object uploads the 256-byte spans
/// that changed since its last upload, not the whole object (opt-in).
#[inline]
pub(crate) fn opt_dirty_spans() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_DIRTY_SPANS", "upload only the changed spans of written buffer objects")
}

/// Whether translation may reuse a proven-stable descriptor-table walk
/// (`LARP_FAST_BIND=1`).
#[inline]
pub(crate) fn opt_fast_bind() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_FAST_BIND", "reuse stable descriptor-table bind work")
}

/// LuciaCNF: whether a submission of written-down lists returns to the title
/// before their translation ends (`LARP_ASYNC_TRANSLATE=1`, with
/// `LARP_ASYNC_SUBMIT=1` and `LARP_DEFER_LISTS=1`): the submissions' thread
/// waits for it, in the submission's place in the queue's order. The
/// title's render thread otherwise stands ~10 ms a frame in
/// `ExecuteCommandLists` for the translation of the frame's last list.
pub(crate) fn opt_async_translate() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_ASYNC_TRANSLATE", "submissions return before their lists' translation ends")
}

/// LuciaCNF: whether the threads on the frame's critical path are raised
/// above the title's other threads (`LARP_LIST_PRIORITY=1`): the threads
/// that translate written-down lists (a submission waits for them) to
/// highest, and each title thread that submits lists to above normal. On a
/// CPU with fewer threads than the console (8 against 16), the title's
/// workers otherwise preempt the render thread and its translators.
pub(crate) fn opt_list_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_LIST_PRIORITY", "raise list translators and submitting title threads")
}

/// Sets the calling thread's priority relative to normal, with
/// [`opt_list_priority`] on.
pub(crate) fn raise_this_thread(delta: i32) {
    if !opt_list_priority() {
        return;
    }
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
    // SAFETY: plain current-thread scheduling hint.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(delta));
    }
}

/// [`raise_this_thread`] once per thread, for a title thread that submits.
pub(crate) fn raise_submitting_thread() {
    thread_local! {
        static RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !RAISED.replace(true) {
        raise_this_thread(1);
    }
}

#[cfg(test)]
mod tests {
    use super::flag_on;
    use std::ffi::OsStr;

    #[test]
    fn unset_or_other_values_leave_the_optimization_on() {
        assert!(flag_on(None));
        assert!(flag_on(Some(OsStr::new("1"))));
        assert!(flag_on(Some(OsStr::new("on"))));
        assert!(flag_on(Some(OsStr::new(""))));
    }

    #[test]
    fn zero_or_off_turn_it_off_even_with_spaces() {
        for v in ["0", "off", "OFF", "Off", "0 ", " 0", "off ", "\t0\r\n"] {
            assert!(
                !flag_on(Some(OsStr::new(v))),
                "{v:?} should turn the flag off"
            );
        }
    }
}
