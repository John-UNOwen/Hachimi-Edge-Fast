// The Inspiration event screen (`Gallop.SingleModeSuccessionEventViewController`, view 1501) has no skip handler of
// its own: the widened dump names no skip on it, which is why the skip lever has no game button to press there
// (ledger item 111). What it does have is the player's own way forward, `OnClickSuccessionButton()`, which the game
// wires up in `SetupSuccessionButton()`. With `skip_inspiration_cut` on, this module lets the game set the button up
// exactly as it does now and then makes the click the player would have made, through the game's own handler, on the
// instance that handler belongs to, a beat after the button appeared.
//
// The three doors are from the live client dump (`run log/introspect-run62.log:24343` to `:24369`):
// `SetupSuccessionButton/0 -> void()`, `OnClickSuccessionButton/0 -> void()` and `UpdateView/0 -> void()`, all
// instance methods. They are armed in every build, not only under `debug_mode`, because the click has to land for a
// player who runs with no probes. The player session of 2026-10-28 (`run log/hachimi (2).log`) crossed `OnEndCutt`
// and `OnCompleteFadeOut` on six Inspiration visits and crossed neither on two that ended in a soft reset; the stay
// on the screen ran 2 to 4 s when the cut closed and 7 to 10 s when it did not. No log this fork owns has ever
// recorded a click here, because no build armed either of those two doors before this file.
//
// The press waits two things, and the second one is what the first run of this module corrected. It waits
// `PRESS_SETTLE_MS` of wall clock over `PRESS_SETTLE_FRAMES` of the view's own `UpdateView` frames, because C64 is
// the reason for waiting at all: asking in the frame a thing was just set up is the shape that left a completion
// closure reading a null on the training cut. And it waits for the game to reach its own `OnEndCutt` for this
// screen's cut, because the build that pressed measured what the arm does not mean: on the Inspiration screen at
// 06:35:38 of the session of 2026-10-30 the client crossed `SetupSuccessionButton` at 38.504 and only then
// `PrepareCutIn` at 38.534 and `PlayCutIn` at 38.546, so a button that exists can sit in front of 3.2 s of cut, and
// the click that build made 392 ms after the arm landed inside the cut it was waiting for. `OnEndCutt` is the door
// the game itself uses to say the cut is over, so the press waits for that, and the arm alone no longer starts a
// countdown to a click. The press goes to the instance `UpdateView` hands us rather than to a pointer this file
// saved earlier, which is the rule every other lever here follows: no pointer is called through after the frame that
// handed it.
//
// Where the cut end is watched from depends on the build, and only one door ever sits on that address. With
// `debug_mode` on, `InheritFlowProbe` hooks `OnEndCutt` and this module reads the cut runs it closes. With it off
// that probe arms nothing, so this module hooks `OnEndCutt` itself, as a door that only counts, and the press reads
// its own count.
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use crate::{
    core::Hachimi,
    il2cpp::{
        api::{il2cpp_class_get_method_from_name, il2cpp_object_get_class, il2cpp_runtime_invoke},
        hook::umamusume::{
            AnimationSpeed, InheritFlowProbe, SceneManager,
            TrainingCuttProbe::{
                self, PROBE_DETAIL_LIMIT, class_for_label, gate_clock_us, CutProbe, SuccessionEndSide,
            },
        },
        types::*,
    },
};

const NO_PARAMS: &[Il2CppTypeEnum] = &[];
// `OnEndCutt/1 -> void(class<Gallop.CutIn.Cutt.CutInTimelineController>)`, the cut end handing the timeline that
// ended (`run log/introspect-run62.log:24351`).
const ONE_INFO: &[Il2CppTypeEnum] = &[Il2CppTypeEnum_IL2CPP_TYPE_CLASS];
const VOID: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_VOID;

// The game's own click handler, resolved on the class at init. `def_method_wrapper_fn!` keeps the press inert when it
// never arrived, the same case the arming log reports as a door that did not install (A4).
def_method_wrapper_fn!(press_succession_button, ON_CLICK_ADDR, (), this: *mut Il2CppObject);

// The cut end, watched here instead of through `InheritFlowProbe` in the builds where that probe arms no doors. It
// counts the crossing and changes nothing else. Traced rather than counted because this door is crossed once per
// Succession visit and the run that needs its lines is the visit that never crossed it: run 73 played 11 visits and
// the shared limit printed 8 (C85).
const END_WATCH_TRACE_LIMIT: usize = 40;
type EndCuttFn = extern "C" fn(this: *mut Il2CppObject, controller: *mut Il2CppObject);
static END_WATCH: CutProbe = CutProbe::traced("SingleModeSuccessionEventViewController::OnEndCutt watched by the auto click", END_WATCH_TRACE_LIMIT);

def_detour! {
    SuccessionEvent_OnEndCuttWatch(this: *mut Il2CppObject, controller: *mut Il2CppObject) {
            if !admit_end_cutt(this) {
            return;
        }

        END_WATCH.count();

        get_orig_fn!(SuccessionEvent_OnEndCuttWatch, EndCuttFn)(this, controller);
    }
    bail {
                get_orig_fn!(SuccessionEvent_OnEndCuttWatch, EndCuttFn)(this, controller)
    }
}

// The one succession screen that can be up at a time, and its arm: which instance the game set the button up on,
// when, how many of that view's frames have passed since, and whether this build has already clicked for it.
static PENDING_INSTANCE: AtomicUsize = AtomicUsize::new(0);
static PENDING_ARMED_MS: AtomicI64 = AtomicI64::new(-1);
static PENDING_FRAMES: AtomicI64 = AtomicI64::new(0);
static PRESSED: AtomicBool = AtomicBool::new(false);
static MISS_REPORTED: AtomicBool = AtomicBool::new(false);

// Held across the press call. `OnClickSuccessionButton` is hooked too, so this is how the module tells its own press
// from a click the player made, without a second copy of the handler.
static PRESS_INSIDE: AtomicBool = AtomicBool::new(false);

static SETUP_CALLS: AtomicUsize = AtomicUsize::new(0);
static GAME_CLICKS: AtomicUsize = AtomicUsize::new(0);
static OUR_PRESSES: AtomicUsize = AtomicUsize::new(0);
// Our press seen from the door side. Counted apart from `OUR_PRESSES`, which numbers the press lines, so one press
// is one log line and one crossing of the game's handler.
static OUR_PRESS_CROSSINGS: AtomicUsize = AtomicUsize::new(0);
static PLAYER_BEAT_US: AtomicUsize = AtomicUsize::new(0);
static PRESS_DROPPED: AtomicUsize = AtomicUsize::new(0);

// How many cut ends had been counted when the game last set the button up, and the gate-clock moment of the newest
// cut end since. The first is what the press compares against; the second is what the press line reports the click
// against. The arm's own moment lives in `PENDING_ARMED_MS`, which the press and the waiting line both read.
static ARM_END_COUNT: AtomicUsize = AtomicUsize::new(0);
static LAST_END_COUNT: AtomicUsize = AtomicUsize::new(0);
static LAST_END_MS: AtomicI64 = AtomicI64::new(-1);

/// How long the auto click waits after the game set the button up before it presses. 250 ms is chosen, not measured:
/// it is the same order as the 200 ms this build already waits before asking a cut-in timeline for its end, which is
/// itself longer than the 176 ms the client waited in run 60a for the reason C64 gives.
pub(crate) const PRESS_SETTLE_MS: i64 = 250;

/// How many of the view's own `UpdateView` frames must pass over that window. Two doors, one window: a wall clock
/// alone cannot tell a frame that ran from a frame the view never got.
pub(crate) const PRESS_SETTLE_FRAMES: i64 = 3;

/// How long after the arm a click that has still not fired is reported. Longer than any settle the view needs and
/// shorter than the 7 to 10 s stays that end in a soft reset, so a run that says nothing here is a run where the click
/// landed. A screen whose cut never closes reports here too, and says that as the reason.
pub(crate) const PRESS_MISS_MS: i64 = 8_000;

/// How many cut ends this build has counted on this screen. `InheritFlowProbe` answers for a build that armed its
/// doors; a build that armed none counts the same door through this module's own watch.
fn cut_end_count() -> usize {
    InheritFlowProbe::cut_runs_closed().unwrap_or_else(|| END_WATCH.calls())
}

/// Whether the screen's own cut is over. `ends_at_arm` is how many times the game had reached its cut end when it
/// wired the button up and `ends_now` how many it has reached since. The build that first pressed answers what a click
/// in front of that is worth: it landed 392 ms after the arm, 2.9 s inside a 3.240 s cut, and the door that sends the
/// inheritance request never ran.
pub(crate) fn succession_cut_over(ends_at_arm: usize, ends_now: usize) -> bool {
    ends_now > ends_at_arm
}

/// Whether the armed screen is due its click. `armed_ms` is when the game set the button up, `-1` when it has not,
/// `frames` counts this view's `UpdateView` visits since then, `now_ms` is the current one, `pressed` says this build
/// already clicked for this arm, and `cut_over` is `succession_cut_over` on this screen's cut-end count. The switch
/// itself is the caller's fast exit.
pub(crate) fn succession_press_due(armed_ms: i64, frames: i64, now_ms: i64, pressed: bool, cut_over: bool) -> bool {
    !pressed && armed_ms >= 0 && cut_over && frames >= PRESS_SETTLE_FRAMES && now_ms - armed_ms >= PRESS_SETTLE_MS
}

/// Called from the Inspiration pump, whose door runs every frame of an Inspiration visit whether or not this view's
/// own `UpdateView` runs. Reports an arm that has not fired, once per arm, and names which of the two waits it is
/// still in: a cut the game never ended, or a view that never reached its settle.
pub(crate) fn note_press_window(now_ms: i64) {
    note_park_silence(now_ms);

    let armed = PENDING_ARMED_MS.load(Ordering::Relaxed);

    if armed < 0 || PRESSED.load(Ordering::Relaxed) || MISS_REPORTED.load(Ordering::Relaxed) || now_ms - armed < PRESS_MISS_MS {
        return;
    }

    MISS_REPORTED.store(true, Ordering::Release);

    let waiting_on = if succession_cut_over(ARM_END_COUNT.load(Ordering::Relaxed), cut_end_count()) {
        "this view's UpdateView never reached its settle"
    }
    else {
        "the game never reached its own cut end, so the click stayed the player's to make"
    };

    warn!(
        "Inspiration auto click still waiting: the button was set up on {:#x} {} ms ago and {waiting_on}",
        PENDING_INSTANCE.load(Ordering::Relaxed),
        now_ms - armed,
    );
}

/// The succession screen the game last set its button up on, or null when no arm is pending. The Inspiration watch
/// reads the cut through this so a parked visit can be described from the screen's own side and not only from the
/// timeline it plays. `SetupSuccessionButton` is armed in every build, so a visit that reached its button has an
/// instance here; one that never got that far has none, and the watch says so.
pub(crate) fn pending_view() -> *mut Il2CppObject {
    let instance = PENDING_INSTANCE.load(Ordering::Relaxed);

    if instance == 0 {
        ::std::ptr::null_mut()
    }
    else {
        instance as *mut Il2CppObject
    }
}

/// How many cut ends this build has counted on this screen, the same number the press rule waits on. The Inspiration
/// watch prints it so a line about a parked cut says whether the game's own cut end ran.
pub(crate) fn cut_ends_counted() -> usize {
    cut_end_count()
}

fn now_ms() -> i64 {
    gate_clock_us() / 1000
}

// The park rescue. A parked Succession visit is one door sequence: the press crossed, the cut-in played out, and
// `OnEndCutt`, the view's cut end that sends the inheritance request, never crossed, so the screen waits forever
// for a callback its own helper never ran. Healthy visits on this client cross `OnEndCutt` 1,295 to 1,300 ms after
// the press (2026-12-10 session visits 1, 2, 3, 5; run 73 visits 1, 3 to 6; the 2026-11-04 session's three), and
// the park has been seen with the skip lever off too (C71, run 62), so this is armed in every build and acts on the
// park itself: once the helper's own timeline has reported its end for `PARK_RESCUE_ENDED_MS` and the press is
// `PARK_RESCUE_AFTER_PRESS_MS` old with no `OnEndCutt`, it runs that helper's own `OnEndAction` with that helper's own
// timeline, which is the call the client's cut end makes. Everything is read from the view on a frame the view
// handed us. `disabled_hooks` on this file's `SuccessionEvent_UpdateView` turns it off with the auto click.

/// How long after the press a visit with no `OnEndCutt` may be rescued. Healthy visits cross at 1.30 s, and the
/// recorded parks were reset 5 to 10 s after the press (run 72 5.4 s, run 73 5 to 6 s, 2026-12-10 10.1 s), so 2.5 s
/// is clear of the first and ahead of all of the second.
pub(crate) const PARK_RESCUE_AFTER_PRESS_MS: i64 = 2_500;

/// How long the helper's timeline must have reported its end before the rescue runs its action. The client's own cut
/// end crosses `OnEndCutt` on the frame its timeline ends, so a full second of `IsEnd` with no crossing is a cut end
/// that is not coming.
pub(crate) const PARK_RESCUE_ENDED_MS: i64 = 1_000;

// `SingleModeSuccessionEvent`, the one view this screen's controller runs on (`AnimationSpeed::INSPIRATION_VIEWS`).
const SUCCESSION_EVENT_VIEW: i32 = 1501;

// The visit the rescue watches, opened where the game sets the button up, in every build.
static VISIT_VIEW: AtomicUsize = AtomicUsize::new(0);
static VISIT_PRESS_MS: AtomicI64 = AtomicI64::new(-1);
static VISIT_ENDED_SINCE_MS: AtomicI64 = AtomicI64::new(-1);
static VISIT_END_CROSSINGS: AtomicUsize = AtomicUsize::new(0);
static VISIT_RESCUED: AtomicBool = AtomicBool::new(false);
static VISIT_LAST_UPDATE_MS: AtomicI64 = AtomicI64::new(-1);
static VISIT_SILENCE_REPORTED: AtomicBool = AtomicBool::new(false);
static RESCUES: AtomicUsize = AtomicUsize::new(0);
static RESCUE_REPEATS_DROPPED: AtomicUsize = AtomicUsize::new(0);

// The view's own cut end, resolved in every build so the rescue has it when the helper's action is gone. Calling the
// address goes through whichever `OnEndCutt` hook this build armed, so the crossing is counted like any other.
def_method_wrapper_fn!(call_on_end_cutt, ON_END_CUTT_ADDR, (), this: *mut Il2CppObject, controller: *mut Il2CppObject);

/// Whether a visit is due its rescue. `view_id` is the view the scene manager is on, `press_ms` when the button was
/// last pressed on this visit (`-1` before any press), `ended_since_ms` since when the helper's timeline has reported
/// its end without a break (`-1` while it does not), `end_crossings` how many times `OnEndCutt` crossed on this visit
/// and `rescued` whether this visit was already rescued.
pub(crate) fn park_rescue_due(view_id: i32, press_ms: i64, ended_since_ms: i64, now_ms: i64, end_crossings: usize, rescued: bool) -> bool {
    !rescued
        && end_crossings == 0
        && view_id == SUCCESSION_EVENT_VIEW
        && press_ms >= 0
        && ended_since_ms >= 0
        && now_ms - press_ms >= PARK_RESCUE_AFTER_PRESS_MS
        && now_ms - ended_since_ms >= PARK_RESCUE_ENDED_MS
}

/// Whether an `OnEndCutt` crossing goes through. Only a visit this build rescued refuses one, and only a crossing after
/// the first: the rescue's own crossing is the first, and a late cut end from the game would send the inheritance
/// request a second time.
pub(crate) fn end_cutt_admitted(rescued: bool, crossings_before: usize) -> bool {
    !(rescued && crossings_before >= 1)
}

fn begin_visit(this: *mut Il2CppObject) {
    VISIT_VIEW.store(this as usize, Ordering::Relaxed);
    VISIT_PRESS_MS.store(-1, Ordering::Relaxed);
    VISIT_ENDED_SINCE_MS.store(-1, Ordering::Relaxed);
    VISIT_END_CROSSINGS.store(0, Ordering::Relaxed);
    VISIT_LAST_UPDATE_MS.store(-1, Ordering::Relaxed);
    VISIT_SILENCE_REPORTED.store(false, Ordering::Relaxed);
    VISIT_RESCUED.store(false, Ordering::Release);
}

/// Said once per visit from the timeline's own per frame door, which runs in builds with the Inspiration skip on: a
/// visit that looks parked while the view's `UpdateView`, the door the rescue rides, has gone quiet. Run 72 counted
/// 37 to 40 `UpdateView` frames in about 310 ms of a playing cut (`run log/player20261031-otherpc.log:7603`,
/// `:9695`), so this is not expected to print; it is here so a park the rescue cannot reach still says why.
fn note_park_silence(now: i64) {
    if VISIT_VIEW.load(Ordering::Relaxed) == 0
        || VISIT_RESCUED.load(Ordering::Acquire)
        || VISIT_END_CROSSINGS.load(Ordering::Relaxed) > 0
        || VISIT_SILENCE_REPORTED.load(Ordering::Relaxed)
    {
        return;
    }

    let press = VISIT_PRESS_MS.load(Ordering::Relaxed);
    let last_update = VISIT_LAST_UPDATE_MS.load(Ordering::Relaxed);

    if press < 0 || now - press < PARK_RESCUE_AFTER_PRESS_MS + PARK_RESCUE_ENDED_MS || (last_update >= 0 && now - last_update < PARK_RESCUE_ENDED_MS) {
        return;
    }

    VISIT_SILENCE_REPORTED.store(true, Ordering::Relaxed);
    warn!(
        "Inspiration park rescue: view {:#x} was pressed {} ms ago with no OnEndCutt, and its UpdateView last ran {} ms ago, so the rescue that rides it cannot act",
        VISIT_VIEW.load(Ordering::Relaxed),
        now - press,
        if last_update < 0 { -1 } else { now - last_update },
    );
}

fn note_visit_press(this: *mut Il2CppObject) {
    if !this.is_null() && VISIT_VIEW.load(Ordering::Relaxed) == this as usize {
        VISIT_PRESS_MS.store(now_ms(), Ordering::Relaxed);
    }
}

/// Called by both `OnEndCutt` doors, this module's own watch and the inheritance probe's, before the game's body.
/// Counts the crossing for the visit and says whether it goes through.
pub(crate) fn admit_end_cutt(this: *mut Il2CppObject) -> bool {
    if this.is_null() || VISIT_VIEW.load(Ordering::Relaxed) != this as usize {
        return true;
    }

    let before = VISIT_END_CROSSINGS.fetch_add(1, Ordering::Relaxed);

    if end_cutt_admitted(VISIT_RESCUED.load(Ordering::Acquire), before) {
        return true;
    }

    let dropped = RESCUE_REPEATS_DROPPED.fetch_add(1, Ordering::Relaxed) + 1;
    warn!("Inspiration park rescue: dropped the game's own OnEndCutt on {this:p} ({dropped} so far), it arrived after this build's rescue already ran the cut end");

    false
}

// Reached from the view's own per frame door, after the game's own `UpdateView` body has run for this frame.
fn watch_park(this: *mut Il2CppObject) {
    if this.is_null() || VISIT_VIEW.load(Ordering::Relaxed) != this as usize {
        return;
    }

    VISIT_LAST_UPDATE_MS.store(now_ms(), Ordering::Relaxed);

    let press = VISIT_PRESS_MS.load(Ordering::Relaxed);

    if press < 0 || VISIT_RESCUED.load(Ordering::Acquire) || VISIT_END_CROSSINGS.load(Ordering::Relaxed) > 0 {
        return;
    }

    let now = now_ms();
    let side = TrainingCuttProbe::succession_end_side(this);
    let watched = if side.end_timeline.is_null() { side.first_timeline } else { side.end_timeline };

    if TrainingCuttProbe::timeline_reports_ended(watched) != Some(true) {
        VISIT_ENDED_SINCE_MS.store(-1, Ordering::Relaxed);
        return;
    }

    let ended_since = match VISIT_ENDED_SINCE_MS.load(Ordering::Relaxed) {
        -1 => {
            VISIT_ENDED_SINCE_MS.store(now, Ordering::Relaxed);
            now
        }
        since => since,
    };

    if !park_rescue_due(SceneManager::requested_view_id(), press, ended_since, now, 0, false) {
        return;
    }

    // The rescue reads "no OnEndCutt" off a count, so it only acts while a door that counts is armed. Without one
    // a healthy visit would look parked.
    if !end_door_counting() {
        VISIT_RESCUED.store(true, Ordering::Release);

        if !BLIND_REPORTED.swap(true, Ordering::AcqRel) {
            warn!("Inspiration park rescue: view {this:p} looks parked, but no OnEndCutt door is armed to count the game's own cut end, so this build leaves the screen alone");
        }

        return;
    }

    rescue_park(this, side, now - press, now - ended_since);
}

static BLIND_REPORTED: AtomicBool = AtomicBool::new(false);

fn end_door_counting() -> bool {
    let interceptor = &Hachimi::instance().interceptor;

    interceptor.is_hooked(SuccessionEvent_OnEndCuttWatch as usize) || interceptor.is_hooked(InheritFlowProbe::end_cutt_door())
}

/// The method an end action delegate runs, as the client names it, for the rescue line.
fn delegate_method_name(action: *mut Il2CppObject) -> &'static str {
    if action.is_null() {
        return "none";
    }

    unsafe {
        let method = (*(action as *mut Il2CppDelegate)).method;
        let name = if method.is_null() { ::std::ptr::null() } else { (*method).name };

        if name.is_null() {
            return "unnamed";
        }

        std::ffi::CStr::from_ptr(name).to_str().unwrap_or("unnamed")
    }
}

/// Runs `action` the way `action.Invoke(timeline)` does in the client, through the delegate class's own `Invoke`, so a
/// lambda or a multicast action runs exactly as the client wired it. A managed exception is caught by the runtime and
/// reported rather than thrown across this door.
fn invoke_end_action(action: *mut Il2CppObject, timeline: *mut Il2CppObject) -> Result<(), &'static str> {
    let class = il2cpp_object_get_class(action);

    if class.is_null() {
        return Err("the action has no class");
    }

    let invoke = il2cpp_class_get_method_from_name(class, c"Invoke".as_ptr(), 1);

    if invoke.is_null() {
        return Err("the action's class has no Invoke/1");
    }

    let mut args: [*mut ::std::os::raw::c_void; 1] = [timeline as *mut ::std::os::raw::c_void];
    let mut exc: *mut Il2CppException = ::std::ptr::null_mut();
    il2cpp_runtime_invoke(invoke, action as *mut ::std::os::raw::c_void, args.as_mut_ptr(), &mut exc);

    if exc.is_null() { Ok(()) } else { Err("the action threw") }
}

fn rescue_park(this: *mut Il2CppObject, side: SuccessionEndSide, since_press_ms: i64, ended_ms: i64) {
    VISIT_RESCUED.store(true, Ordering::Release);

    let rescue = RESCUES.fetch_add(1, Ordering::Relaxed) + 1;
    let helpers = TrainingCuttProbe::succession_helper_summary(this);

    warn!(
        "Inspiration park rescue {rescue}: view {this:p} pressed {since_press_ms} ms ago, its cut-in reports ended for {ended_ms} ms and OnEndCutt never crossed; {helpers}",
    );

    let how = if !side.end_action.is_null() && !side.end_timeline.is_null() {
        let target = unsafe { (*(side.end_action as *mut Il2CppDelegate)).target };
        let bound = if ::std::ptr::eq(target, this) { "bound to this view" } else { "bound elsewhere" };

        match invoke_end_action(side.end_action, side.end_timeline) {
            Ok(()) => format!(
                "ran helper {}'s own OnEndAction ({}, {bound}) with its timeline {:#x}",
                side.end_index,
                delegate_method_name(side.end_action),
                side.end_timeline as usize,
            ),
            Err(why) => format!("helper {}'s own OnEndAction did not run: {why}", side.end_index),
        }
    }
    else if !side.first_timeline.is_null() && unsafe { ON_END_CUTT_ADDR } != 0 {
        call_on_end_cutt(this, side.first_timeline);
        format!("no helper carried an end action, so ran the view's own OnEndCutt with timeline {:#x}", side.first_timeline as usize)
    }
    else {
        "no helper carried an end action or a timeline, so nothing was run and the screen stays the player's".to_owned()
    };

    let crossed = VISIT_END_CROSSINGS.load(Ordering::Relaxed);

    warn!(
        "Inspiration park rescue {rescue}: {how}; OnEndCutt crossed {crossed} time(s) on this visit after it",
    );
}

// The game set the button up: arm this instance for a click it has not had yet, on the count of crossings the door
// already took, and remember how many cut ends had gone by, which is what the press waits for.
fn arm_press(this: *mut Il2CppObject, armed_number: usize) {
    let now = now_ms();
    let ends = cut_end_count();

    PENDING_INSTANCE.store(this as usize, Ordering::Relaxed);
    PENDING_ARMED_MS.store(now, Ordering::Relaxed);
    PENDING_FRAMES.store(0, Ordering::Relaxed);
    PRESSED.store(false, Ordering::Release);
    MISS_REPORTED.store(false, Ordering::Release);
    ARM_END_COUNT.store(ends, Ordering::Relaxed);
    LAST_END_COUNT.store(ends, Ordering::Relaxed);
    LAST_END_MS.store(now, Ordering::Relaxed);

    if armed_number <= PROBE_DETAIL_LIMIT {
        info!("Inspiration auto click armed {armed_number}: the game set the succession button up on {this:p} with {ends} cut ends already counted, waiting for its own cut end and then {PRESS_SETTLE_MS} ms and {PRESS_SETTLE_FRAMES} frames");
    }
}

// Reached from the view's own per frame door, so `this` is an instance the game is holding right now.
fn pump_press(this: *mut Il2CppObject) {
    let instance = this as usize;

    if PENDING_INSTANCE.load(Ordering::Relaxed) != instance || PRESSED.load(Ordering::Relaxed) {
        return;
    }

    let armed = PENDING_ARMED_MS.load(Ordering::Relaxed);
    let now = now_ms();
    let frames = PENDING_FRAMES.fetch_add(1, Ordering::Relaxed) + 1;

    // The cut end, watched on the count rather than on a door of this module's own in a probe build. A rise since the
    // arm is stamped with this frame's time, which is what the press line reports the click against.
    let ends = cut_end_count();

    if ends > LAST_END_COUNT.swap(ends, Ordering::Relaxed) {
        LAST_END_MS.store(now, Ordering::Relaxed);
    }

    let armed_ends = ARM_END_COUNT.load(Ordering::Relaxed);

    if !succession_press_due(armed, frames, now, false, succession_cut_over(armed_ends, ends)) {
        return;
    }

    // Nothing resolved behind the door: say it once through the wrapper and leave the screen its own click.
    if unsafe { ON_CLICK_ADDR } == 0 {
        PRESSED.store(true, Ordering::Release);
        press_succession_button(this);

        return;
    }

    if PRESS_INSIDE.swap(true, Ordering::AcqRel) {
        let dropped = PRESS_DROPPED.fetch_add(1, Ordering::Relaxed) + 1;

        if dropped <= PROBE_DETAIL_LIMIT {
            warn!("Inspiration auto click {dropped} dropped: a press is already inside the door for {this:p}");
        }

        return;
    }

    PRESSED.store(true, Ordering::Release);
    let presses = OUR_PRESSES.fetch_add(1, Ordering::Relaxed) + 1;
    let since_end_ms = now - LAST_END_MS.load(Ordering::Relaxed);

    press_succession_button(this);
    PRESS_INSIDE.store(false, Ordering::Release);

    if presses <= PROBE_DETAIL_LIMIT {
        info!("Inspiration auto click {presses}: pressed OnClickSuccessionButton on {this:p} {} ms after the game set the button up and {since_end_ms} ms after its own cut end, on frame {frames} of the settle", now - armed);
    }
}

type SuccessionVoidFn = extern "C" fn(this: *mut Il2CppObject);

def_detour! {
    SuccessionEvent_SetupSuccessionButton(this: *mut Il2CppObject) {
            SETUP_CALLS.fetch_add(1, Ordering::Relaxed);
        // The inheritance probe keeps the leg that starts here. It counts the crossing whether or not this lever is
        // on, and does nothing at all when its own doors were never armed.
        InheritFlowProbe::note_succession_button_setup();

        get_orig_fn!(SuccessionEvent_SetupSuccessionButton, SuccessionVoidFn)(this);

        // The park rescue's visit opens here whatever the lever says: the park happens with it off too.
        if !this.is_null() {
            begin_visit(this);
        }

        // Armed after the game's own wiring ran, so the listeners the game added are in place before anything is
        // asked of them.
        if AnimationSpeed::skip_inspiration_cut() && !this.is_null() {
            arm_press(this, SETUP_CALLS.load(Ordering::Relaxed));
        }
    }
    bail {
                get_orig_fn!(SuccessionEvent_SetupSuccessionButton, SuccessionVoidFn)(this)
    }
}

def_detour! {
    SuccessionEvent_OnClickSuccessionButton(this: *mut Il2CppObject) {
            // The click closes the probe's press leg and opens the one that runs to the teardown, for a player's
        // click and for this build's press alike; the lines this module prints name which was which.
        InheritFlowProbe::note_succession_button_click();
        note_visit_press(this);

        // The press this build made comes back through here, and the original is the handler that press is for,
        // so both paths call it and only the bookkeeping differs.
        if PRESS_INSIDE.load(Ordering::Acquire) {
            OUR_PRESS_CROSSINGS.fetch_add(1, Ordering::Relaxed);
        }
        else {
            let clicks = GAME_CLICKS.fetch_add(1, Ordering::Relaxed) + 1;

            if !this.is_null() && PENDING_INSTANCE.load(Ordering::Relaxed) == this as usize && !PRESSED.load(Ordering::Relaxed) {
                let beaten = PLAYER_BEAT_US.fetch_add(1, Ordering::Relaxed) + 1;
                let waited = now_ms() - PENDING_ARMED_MS.load(Ordering::Relaxed);

                PENDING_INSTANCE.store(0, Ordering::Relaxed);
                PENDING_ARMED_MS.store(-1, Ordering::Relaxed);

                if beaten <= PROBE_DETAIL_LIMIT {
                    info!("Inspiration auto click {beaten} stood down: the player clicked {this:p} {waited} ms after the game set the button up");
                }
            }

            if clicks > PROBE_DETAIL_LIMIT && clicks % PROBE_DETAIL_LIMIT == 0 {
                info!("Inspiration click door: {clicks} clicks on the succession button this run");
            }
        }

        get_orig_fn!(SuccessionEvent_OnClickSuccessionButton, SuccessionVoidFn)(this);
    }
    bail {
                get_orig_fn!(SuccessionEvent_OnClickSuccessionButton, SuccessionVoidFn)(this)
    }
}

def_detour! {
    SuccessionEvent_UpdateView(this: *mut Il2CppObject) {
            // One atomic load on the fast path: with the option off this door does nothing but the original call.
            if AnimationSpeed::skip_inspiration_cut() && !this.is_null() {
            pump_press(this);
        }

        get_orig_fn!(SuccessionEvent_UpdateView, SuccessionVoidFn)(this);

        // After the game's own frame, so a cut end the client runs this frame is counted before the rescue looks.
        watch_park(this);
    }
    bail {
                get_orig_fn!(SuccessionEvent_UpdateView, SuccessionVoidFn)(this)
    }
}

pub fn init(umamusume: *const Il2CppImage) {
    // Armed in every build: a player who never turns `debug_mode` on still gets the click.
    let Some(class) = class_for_label(umamusume, "Gallop.SingleModeSuccessionEventViewController") else {
        warn!("Inspiration auto click: no SingleModeSuccessionEventViewController in this client, the screen keeps its own click");
        return;
    };

    let on_click_addr = unsafe { AnimationSpeed::resolve_method(class, "OnClickSuccessionButton", NO_PARAMS, VOID) };
    let setup_addr = unsafe { AnimationSpeed::resolve_method(class, "SetupSuccessionButton", NO_PARAMS, VOID) };
    let update_addr = unsafe { AnimationSpeed::resolve_method(class, "UpdateView", NO_PARAMS, VOID) };

    unsafe { ON_CLICK_ADDR = on_click_addr };

    // The view's own cut end, resolved in every build because the park rescue may have to call it.
    let on_end_cutt_addr = unsafe { AnimationSpeed::resolve_method(class, "OnEndCutt", ONE_INFO, VOID) };
    unsafe { ON_END_CUTT_ADDR = on_end_cutt_addr };

    // The cut end, watched from here in the build where `InheritFlowProbe` arms no doors at all. Which side watches it
    // is decided by the same setting that probe keys its own arming on, so one address ever carries one hook.
    let watch_end_here = !Hachimi::instance().config.load().debug_mode;
    let end_addr = if watch_end_here { on_end_cutt_addr } else { 0 };

    let mut missing: Vec<&str> = Vec::new();
    let mut installed = 0usize;

    if on_click_addr != 0 {
        new_hook!(on_click_addr, SuccessionEvent_OnClickSuccessionButton);
        installed += 1;
    }
    else {
        missing.push("OnClickSuccessionButton()");
    }

    if setup_addr != 0 {
        new_hook!(setup_addr, SuccessionEvent_SetupSuccessionButton);
        installed += 1;
    }
    else {
        missing.push("SetupSuccessionButton()");
    }

    if update_addr != 0 {
        new_hook!(update_addr, SuccessionEvent_UpdateView);
        installed += 1;
    }
    else {
        missing.push("UpdateView()");
    }

    if end_addr != 0 {
        new_hook!(end_addr, SuccessionEvent_OnEndCuttWatch);
        installed += 1;
    }
    else if watch_end_here {
        missing.push("OnEndCutt() watched here");
    }

    let ends_read_from = match (watch_end_here, end_addr != 0) {
        (true, true) => "counting the cut end through this module's own door",
        (true, false) => "with no cut-end door resolved, so the press never presses and the click stays the player's",
        (false, _) => "counting the cut end through the inheritance probe",
    };
    // The fourth door is only armed in the build where the probe leaves that address free, so the number the line
    // counts up to is the number this module had doors to arm.
    let door_count = 3 + usize::from(watch_end_here);

    info!(
        "Inspiration auto click: {installed} of {door_count} doors armed on SingleModeSuccessionEventViewController in every build, waiting for the game's own cut end and then {} ms and {} frames on the view's own frames, {ends_read_from}",
        PRESS_SETTLE_MS,
        PRESS_SETTLE_FRAMES,
    );
    info!(
        "Inspiration park rescue: armed in every build on UpdateView, runs the cut-in helper's own OnEndAction when the press is {} ms old, its timeline has reported ended for {} ms and OnEndCutt never crossed; OnEndCutt {}",
        PARK_RESCUE_AFTER_PRESS_MS,
        PARK_RESCUE_ENDED_MS,
        if on_end_cutt_addr != 0 { "resolved" } else { "not resolved" },
    );

    if !missing.is_empty() {
        warn!("Inspiration auto click: not armed on {}", missing.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unarmed_screen_is_never_clicked() {
        assert!(!succession_press_due(-1, 90, 90_000, false, true), "the game has not set the button up yet");
        assert!(!succession_press_due(1_000, 90, 90_000, true, true), "this build already clicked for this arm");
    }

    #[test]
    fn the_press_waits_out_both_the_wall_clock_and_the_view_frames() {
        assert!(!succession_press_due(1_000, 2, 1_250, false, true), "one frame short of the settle");
        assert!(!succession_press_due(1_000, 3, 1_249, false, true), "1 ms short of the settle");
        assert!(succession_press_due(1_000, 3, 1_250, false, true), "both windows are due at the settle");
        assert!(succession_press_due(1_000, 9, 12_000, false, true), "a view that ticked slowly is still due its click");
    }

    // The run line this rule replaces. At 06:35:38 of the session of 2026-10-30 this build pressed 392 ms and 3 frames
    // after `SetupSuccessionButton`, with the cut end at zero crossings, `PrepareCutIn` 30 ms after the arm and
    // `PlayCutIn` 40 ms after it, and that visit sat on the screen until a soft reset 176 s later. A settle alone is
    // not a permission to click.
    #[test]
    fn a_button_in_front_of_a_live_cut_is_not_clicked() {
        assert!(!succession_press_due(1_000, 9, 30_000, false, false), "the settle ran out and the game still has its cut");
        assert!(!succession_cut_over(0, 0), "no cut end has gone by since the button was set up");
        assert!(succession_cut_over(0, 1), "the game reached its own cut end after arming the button");
        assert!(succession_cut_over(3, 4), "and a screen ending a later cut counts the same way");
        assert!(!succession_cut_over(4, 4), "an end that went by before the arm belongs to an earlier cut");
    }

    // The 2026-12-10 park: press at 48.774, both timelines ended at 50.385 or earlier, no OnEndCutt, soft reset at
    // 58.888. Healthy visits of the same session crossed OnEndCutt 1,295 to 1,300 ms after the press.
    #[test]
    fn the_rescue_waits_out_a_healthy_cut_end_and_acts_on_a_park() {
        let press = 48_774;
        let ended = 50_385;

        assert!(!park_rescue_due(1501, press, ended, press + 1_300, 1, false), "a visit whose OnEndCutt crossed is left alone");
        assert!(!park_rescue_due(1501, press, press + 1_270, press + PARK_RESCUE_AFTER_PRESS_MS - 1, 0, false), "inside the press window, though ended long enough");
        assert!(!park_rescue_due(1501, press, ended, ended + PARK_RESCUE_ENDED_MS - 1, 0, false), "the timeline has not been ended long enough");
        assert!(park_rescue_due(1501, press, ended, ended + PARK_RESCUE_ENDED_MS, 0, false), "the park, 2.6 s after the press");
        assert!(park_rescue_due(1501, press, ended, 58_000, 0, false), "and still before the player's reset");
        assert!(!park_rescue_due(1501, press, ended, 58_000, 0, true), "a visit is rescued once");
        assert!(!park_rescue_due(1501, -1, ended, 58_000, 0, false), "no press, no rescue: the button is still the player's");
        assert!(!park_rescue_due(1501, press, -1, 58_000, 0, false), "a timeline that does not report its end is not parked");
        assert!(!park_rescue_due(1101, press, ended, 58_000, 0, false), "the scene already left the Succession view");
    }

    #[test]
    fn the_rescue_admits_its_own_cut_end_and_drops_a_late_second_one() {
        assert!(end_cutt_admitted(false, 0), "the game's own cut end on a healthy visit");
        assert!(end_cutt_admitted(false, 1), "nothing is dropped on a visit this build never rescued");
        assert!(end_cutt_admitted(true, 0), "the rescue's own crossing");
        assert!(!end_cutt_admitted(true, 1), "a game cut end after the rescue would send the request twice");
    }

    #[test]
    fn the_rescue_window_sits_between_a_healthy_cut_end_and_the_recorded_resets() {
        assert!(PARK_RESCUE_AFTER_PRESS_MS > 1_300 + PARK_RESCUE_ENDED_MS / 2, "clear of the 1.30 s healthy cut end");
        assert!(PARK_RESCUE_AFTER_PRESS_MS + PARK_RESCUE_ENDED_MS < 5_000, "ahead of the earliest recorded reset, 5 s after the press");
    }

    #[test]
    fn the_window_is_wider_than_a_slow_player_and_narrower_than_a_stuck_run() {
        assert!(PRESS_SETTLE_MS >= 200, "the settle does not drop below the window this build already uses for a cut-in ask");
        assert!(PRESS_MISS_MS > 6_000, "the waiting line has to sit past a stay the player would have clicked through");
    }
}
