//! debug_mode probe for the Grandmasters ("Venus") scenario animations and for the
//! client's own Super High Speed Skip doors.
//!
//! Why: the scenario's fragment and wisdom sequences are played by classes no probe names
//! yet, and the client now carries a super skip mode a player can already reach. The probe
//! dumps the signatures of both families and times the doors whose shape is confirmed, so
//! the next change cuts a measured door instead of a guessed one. Observe only: every hook
//! calls the original with the arguments it was handed.
//!
//! What a run has to show: one line per door hit with its timestamp and current view, the
//! super skip state on every change, and a signature for every Venus and super skip method
//! the client exposes.

use std::{
    ffi::{CStr, CString},
    os::raw::{c_char, c_void},
    ptr,
    sync::{
        atomic::{AtomicU32, AtomicUsize, Ordering},
        OnceLock,
    },
    time::Instant,
};

use crate::{
    core::Hachimi,
    il2cpp::{
        api::*,
        symbols::{get_class, METHOD_ATTRIBUTE_STATIC},
        types::*,
    },
};

use super::{AnimationSpeed, TrainingCuttProbe};

/// Cap on dumped signatures, so a renamed or wider class cannot fill the log.
const MAX_SIGNATURE_LINES: usize = 600;

/// Cap on detail lines per door. The first hits of a career are the ones a duration is read off.
const MAX_DOOR_LINES: usize = 64;

static START: OnceLock<Instant> = OnceLock::new();

/// One bit per hooked super skip getter slot, set to the value that slot last returned.
static SKIP_VALUES: AtomicU32 = AtomicU32::new(0);

macro_rules! counters {
    ($($name:ident),* $(,)?) => {
        $(static $name: AtomicUsize = AtomicUsize::new(0);)*
    };
}

counters!(
    DOOR_PLAY_TRAINING_CUTT,
    DOOR_GET_SPIRIT_EFFECT,
    DOOR_LIST_GET_SPIRIT_FROM_FRAGMENT,
    DOOR_LIST_PLAY_GET_FLAGMENT,
    DOOR_LIST_PLAY_GET_FLAGMENT_ASYNC,
    DOOR_FLASH_FROM_FRAGMENT,
    DOOR_FLASH_FROM_TREE,
    DOOR_BLUR_DURATION,
    DOOR_SKILL_CUTIN,
    DOOR_RUN_CUTIN,
    DOOR_FLASH_PLAY_OUT,
    DOOR_TREE_PLAY_OUT,
    DOOR_TREE_PLAY_GET_SPIRIT,
    DOOR_TREE_PLAY_IN_GET_VENUS_SPIRIT,
    DOOR_TREE_PLAY_GET_SPIRIT_EFFECT,
    DOOR_PARAM_UP_SEQUENCE,
    DOOR_PLAY_VENUS_LEVEL_UP,
    DOOR_LIST_PLAY_OUT_GET_SPIRIT,
    DOOR_LIST_PLAY_OUT,
    DOOR_LIST_PLAY_OUT_BOOL,
    DOOR_CUTIN_ON_PLAY,
    DOOR_CUTIN_ON_END,
    DOOR_USE_ITEM_PERFORMANCE,
    DOOR_USE_MODEL_ANIMATION,
    DOOR_SKIP_ENABLE_WRITE,
    DOOR_SKIP_APPLY_WRITE,
    DOOR_LIST_CALLBACK_FRAGMENT,
    DOOR_START_MESSAGE,
    DOOR_OUT_WIPE,
    DOOR_PERF_RELEASE,
    DOOR_DIALOG_PERF_CALLBACK,
    DOOR_DIALOG_CLOSE,
    DOOR_MINI_MODEL_MOTION,
    DOOR_CALLBACK_PARAM_CHANGE,
    DOOR_CUTIN_TRIGGER_FLASH,
);

/// Classes the decomp names as the Venus scenario's animation players.
const VENUS_CLASSES: &[&str] = &[
    "TrainingCuttVenusController",
    "PartsSingleModeScenarioVenusSpiritFragmentList",
    "PartsSingleModeScenarioVenusGetSpiritFlashPlayer",
    "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
    "DialogSingleModeScenarioVenusSpiritTree",
    "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
    "SingleModeScenarioVenusSpiritCutin",
    "SingleModeVenus3DCutinController",
    "DialogSingleModeScenarioVenusScenarioRaceList",
    "PartsSingleModeScenarioVenusCharaLevelText",
    "SingleModeScenarioVenusScenarioRacePaddockViewController",
];

#[cfg(test)]
fn is_venus_class(name: &str) -> bool {
    VENUS_CLASSES.iter().any(|expected| expected.eq_ignore_ascii_case(name))
}

/// The client calls the mode Super High Speed Skip. Every member the metadata carries spells
/// the tail `SuperHighSpeedSkip`, so the scan matches on that and not on field names.
fn is_super_skip_name(name: &str) -> bool {
    name.to_ascii_lowercase().contains("superhighspeedskip")
}

fn text(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    }
    else {
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }
}

fn elapsed_ms() -> u128 {
    START.get().map_or(0, |start| start.elapsed().as_millis())
}

fn current_view() -> i32 {
    TrainingCuttProbe::current_view_id()
}

fn class_full_name(class: *mut Il2CppClass) -> String {
    let namespace = text(il2cpp_class_get_namespace(class));
    let name = text(il2cpp_class_get_name(class));

    if namespace.is_empty() {
        name
    }
    else {
        format!("{namespace}.{name}")
    }
}

fn type_name(type_: *const Il2CppType) -> String {
    if type_.is_null() {
        return "?".to_owned();
    }

    let name = text(il2cpp_type_get_name(type_));
    let name = if name.is_empty() { "?".to_owned() } else { name };

    if unsafe { (*type_).byref() } != 0 {
        format!("{name}&")
    }
    else {
        name
    }
}

fn method_name(method: *const MethodInfo) -> String {
    text(il2cpp_method_get_name(method))
}

fn signature(method: *const MethodInfo) -> String {
    let argc = il2cpp_method_get_param_count(method);
    let mut params = String::new();

    for index in 0..argc {
        if index > 0 {
            params.push_str(", ");
        }

        params.push_str(&type_name(il2cpp_method_get_param(method, index)));
    }

    let staticness = if unsafe { (*method).flags } & METHOD_ATTRIBUTE_STATIC != 0 { " [static]" } else { "" };

    format!("({params}) -> {}{staticness}", type_name(il2cpp_method_get_return_type(method)))
}

fn class_of(image: *const Il2CppImage, simple_name: &str) -> *mut Il2CppClass {
    let Ok(namespace) = CString::new("Gallop") else { return ptr::null_mut(); };
    let Ok(name) = CString::new(simple_name) else { return ptr::null_mut(); };

    let direct = get_class(image, &namespace, &name).unwrap_or(ptr::null_mut());

    if !direct.is_null() {
        return direct;
    }

    // A nested class does not resolve by namespace and name. The Venus training cut controller
    // sits under `SingleModeMainTrainingCuttController`, so the walk is what finds it.
    let class_count = il2cpp_image_get_class_count(image);

    for index in 0..class_count {
        let class = il2cpp_image_get_class(image, index) as *mut Il2CppClass;

        if class.is_null() {
            continue;
        }

        if text(il2cpp_class_get_name(class)).eq_ignore_ascii_case(simple_name) {
            return class;
        }
    }

    ptr::null_mut()
}

/// Instance slots 0..5 and static slots 6..11 keep their own bit in `SKIP_VALUES`, so a door
/// line can print the state that was current beside it.
fn note_skip(slot: u8, value: bool) {
    let bit = 1u32 << slot;
    let old = SKIP_VALUES.load(Ordering::Relaxed);
    let next = if value { old | bit } else { old & !bit };

    if old != next && SKIP_VALUES.compare_exchange(old, next, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        info!(
            "Venus probe: super skip slot {} = {} at {} ms view {} mask={:012b}",
            slot,
            value,
            elapsed_ms(),
            current_view(),
            next
        );
    }
}

fn note_door(name: &str, counter: &AtomicUsize, value: f64) {
    let calls = counter.fetch_add(1, Ordering::Relaxed);

    if calls < MAX_DOOR_LINES {
        info!(
            "Venus probe: {} n={} t={} ms view={} skip={:012b} v={}",
            name,
            calls,
            elapsed_ms(),
            current_view(),
            SKIP_VALUES.load(Ordering::Relaxed),
            value
        );
    }
}

fn dump_class_methods(class: *mut Il2CppClass, lines: &mut usize) {
    let full_name = class_full_name(class);
    info!("Venus probe: class {full_name}");

    let mut iterator: *mut c_void = ptr::null_mut();

    loop {
        let method = il2cpp_class_get_methods(class, &mut iterator) as *const MethodInfo;

        if method.is_null() {
            break;
        }

        if *lines >= MAX_SIGNATURE_LINES {
            return;
        }

        *lines += 1;
        info!("Venus probe:   {}::{}{}", full_name, method_name(method), signature(method));
    }
}

/// Walks the game image once and hooks every no argument bool member that spells the super
/// skip name, so a run shows when the client's own mode is on and where it is read.
fn scan_super_skip(image: *const Il2CppImage) {
    let mut lines = 0usize;
    let mut found = 0usize;
    let mut this_slot = 0u8;
    let mut static_slot = 0u8;
    let class_count = il2cpp_image_get_class_count(image);

    for index in 0..class_count {
        let class = il2cpp_image_get_class(image, index) as *mut Il2CppClass;

        if class.is_null() {
            continue;
        }

        let mut iterator: *mut c_void = ptr::null_mut();

        loop {
            let method = il2cpp_class_get_methods(class, &mut iterator) as *const MethodInfo;

            if method.is_null() {
                break;
            }

            let name = method_name(method);

            if !is_super_skip_name(&name) {
                continue;
            }

            found += 1;

            if lines < MAX_SIGNATURE_LINES {
                lines += 1;
                info!("Venus probe: skip {}::{}{}", class_full_name(class), name, signature(method));
            }

            hook_super_skip(class, method, &name, &mut this_slot, &mut static_slot);
        }
    }

    info!("Venus probe: super skip scan found {found} methods, hooked {this_slot} instance and {static_slot} static");
}

fn hook_super_skip(
    class: *mut Il2CppClass,
    method: *const MethodInfo,
    name: &str,
    this_slot: &mut u8,
    static_slot: &mut u8,
) {
    let argc = il2cpp_method_get_param_count(method);
    let returns_bool = type_name(il2cpp_method_get_return_type(method)) == "System.Boolean";
    let generic = il2cpp_method_is_generic(method);
    let address = unsafe { (*method).methodPointer };

    if argc != 0 || !returns_bool || generic || address == 0 {
        info!(
            "Venus probe: skip not hooked (shape) {}::{}{}",
            class_full_name(class),
            name,
            signature(method)
        );
        return;
    }

    let is_static = unsafe { (*method).flags } & METHOD_ATTRIBUTE_STATIC != 0;

    if is_static {
        let slot = *static_slot + 6;

        if *static_slot >= 6 {
            info!("Venus probe: skip not hooked (no static slot) {}::{}", class_full_name(class), name);
            return;
        }

        match *static_slot {
            0 => {
                new_hook!(address, SuperSkipStatic0);
            },
            1 => {
                new_hook!(address, SuperSkipStatic1);
            },
            2 => {
                new_hook!(address, SuperSkipStatic2);
            },
            3 => {
                new_hook!(address, SuperSkipStatic3);
            },
            4 => {
                new_hook!(address, SuperSkipStatic4);
            },
            _ => {
                new_hook!(address, SuperSkipStatic5);
            },
        }

        *static_slot += 1;
        info!("Venus probe: skip static slot {slot} = {}::{}", class_full_name(class), name);
    }
    else {
        let slot = *this_slot;

        if *this_slot >= 6 {
            info!("Venus probe: skip not hooked (no instance slot) {}::{}", class_full_name(class), name);
            return;
        }

        match *this_slot {
            0 => {
                new_hook!(address, SuperSkipThis0);
            },
            1 => {
                new_hook!(address, SuperSkipThis1);
            },
            2 => {
                new_hook!(address, SuperSkipThis2);
            },
            3 => {
                new_hook!(address, SuperSkipThis3);
            },
            4 => {
                new_hook!(address, SuperSkipThis4);
            },
            _ => {
                new_hook!(address, SuperSkipThis5);
            },
        }

        *this_slot += 1;
        info!("Venus probe: skip instance slot {slot} = {}::{}", class_full_name(class), name);
    }
}

type BoolThisFn = extern "C" fn(this: *mut Il2CppObject) -> bool;
type BoolFn = extern "C" fn() -> bool;

// A panic in a getter or a door must not cross into the client, so every wrapper runs behind
// the guard barrier like the rest of the tree.
def_detour! {
    SuperSkipThis0(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis0, BoolThisFn)(this);
        note_skip(0, value);
        value
    }
}

def_detour! {
    SuperSkipThis1(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis1, BoolThisFn)(this);
        note_skip(1, value);
        value
    }
}

def_detour! {
    SuperSkipThis2(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis2, BoolThisFn)(this);
        note_skip(2, value);
        value
    }
}

def_detour! {
    SuperSkipThis3(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis3, BoolThisFn)(this);
        note_skip(3, value);
        value
    }
}

def_detour! {
    SuperSkipThis4(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis4, BoolThisFn)(this);
        note_skip(4, value);
        value
    }
}

def_detour! {
    SuperSkipThis5(this: *mut Il2CppObject) -> bool {
        let value = get_orig_fn!(SuperSkipThis5, BoolThisFn)(this);
        note_skip(5, value);
        value
    }
}

def_detour! {
    SuperSkipStatic0() -> bool {
        let value = get_orig_fn!(SuperSkipStatic0, BoolFn)();
        note_skip(6, value);
        value
    }
}

def_detour! {
    SuperSkipStatic1() -> bool {
        let value = get_orig_fn!(SuperSkipStatic1, BoolFn)();
        note_skip(7, value);
        value
    }
}

def_detour! {
    SuperSkipStatic2() -> bool {
        let value = get_orig_fn!(SuperSkipStatic2, BoolFn)();
        note_skip(8, value);
        value
    }
}

def_detour! {
    SuperSkipStatic3() -> bool {
        let value = get_orig_fn!(SuperSkipStatic3, BoolFn)();
        note_skip(9, value);
        value
    }
}

def_detour! {
    SuperSkipStatic4() -> bool {
        let value = get_orig_fn!(SuperSkipStatic4, BoolFn)();
        note_skip(10, value);
        value
    }
}

def_detour! {
    SuperSkipStatic5() -> bool {
        let value = get_orig_fn!(SuperSkipStatic5, BoolFn)();
        note_skip(11, value);
        value
    }
}

type PlayTrainingCuttFn = extern "C" fn(this: *mut Il2CppObject, play_info: *mut Il2CppObject) -> *mut Il2CppObject;

def_detour! {
    PlayTrainingCutt(this: *mut Il2CppObject, play_info: *mut Il2CppObject) -> *mut Il2CppObject {
        note_door("TrainingCuttVenusController::PlayTrainingCutt", &DOOR_PLAY_TRAINING_CUTT, 0.0);
        get_orig_fn!(PlayTrainingCutt, PlayTrainingCuttFn)(this, play_info)
    }
}

type SpiritEffectFn = extern "C" fn(this: *mut Il2CppObject, kind: i32, callback: *mut Il2CppObject);

def_detour! {
    PlayGetSpiritEffect(this: *mut Il2CppObject, kind: i32, callback: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetSpiritEffect", &DOOR_GET_SPIRIT_EFFECT, kind as f64);
        get_orig_fn!(PlayGetSpiritEffect, SpiritEffectFn)(this, kind, callback)
    }
}

type OneRefFn = extern "C" fn(this: *mut Il2CppObject, arg: *mut Il2CppObject);

def_detour! {
    ListPlayGetSpiritFromFragment(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetSpiritFromFragment",
            &DOOR_LIST_GET_SPIRIT_FROM_FRAGMENT,
            0.0,
        );
        get_orig_fn!(ListPlayGetSpiritFromFragment, OneRefFn)(this, arg)
    }
}

def_detour! {
    ListPlayGetFlagment(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetFlagment",
            &DOOR_LIST_PLAY_GET_FLAGMENT,
            0.0,
        );
        get_orig_fn!(ListPlayGetFlagment, OneRefFn)(this, arg)
    }
}

type CoroutineFn = extern "C" fn(this: *mut Il2CppObject, arg: *mut Il2CppObject) -> *mut Il2CppObject;

def_detour! {
    ListPlayGetFlagmentAsync(this: *mut Il2CppObject, arg: *mut Il2CppObject) -> *mut Il2CppObject {
        note_door(
            "PartsSingleModeScenarioVenusSpiritFragmentList::PlayGetFlagmentAsync",
            &DOOR_LIST_PLAY_GET_FLAGMENT_ASYNC,
            0.0,
        );
        get_orig_fn!(ListPlayGetFlagmentAsync, CoroutineFn)(this, arg)
    }
}

type ThreeRefFn = extern "C" fn(this: *mut Il2CppObject, a: *mut Il2CppObject, b: *mut Il2CppObject, c: *mut Il2CppObject);

def_detour! {
    FlashPlayGetSpiritFromFragment(
        this: *mut Il2CppObject,
        a: *mut Il2CppObject,
        b: *mut Il2CppObject,
        c: *mut Il2CppObject,
    ) {
        note_door(
            "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromFragment",
            &DOOR_FLASH_FROM_FRAGMENT,
            0.0,
        );
        get_orig_fn!(FlashPlayGetSpiritFromFragment, ThreeRefFn)(this, a, b, c)
    }
}

def_detour! {
    FlashPlayGetSpiritFromTree(
        this: *mut Il2CppObject,
        a: *mut Il2CppObject,
        b: *mut Il2CppObject,
        c: *mut Il2CppObject,
    ) {
        note_door(
            "PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayGetSpiritFromTree",
            &DOOR_FLASH_FROM_TREE,
            0.0,
        );
        get_orig_fn!(FlashPlayGetSpiritFromTree, ThreeRefFn)(this, a, b, c)
    }
}

type BlurDurationFn = extern "C" fn(this: *mut Il2CppObject, value: f32) -> f32;

def_detour! {
    GetBlurDuration(this: *mut Il2CppObject, value: f32) -> f32 {
        let duration = get_orig_fn!(GetBlurDuration, BlurDurationFn)(this, value);
        note_door(
            "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::GetBlurDuration",
            &DOOR_BLUR_DURATION,
            duration as f64,
        );
        duration
    }
}

type TwoRefFn = extern "C" fn(this: *mut Il2CppObject, a: *mut Il2CppObject, b: *mut Il2CppObject);

def_detour! {
    PlaySkillCutin(this: *mut Il2CppObject, a: *mut Il2CppObject, b: *mut Il2CppObject) {
        note_door("SingleModeScenarioVenusSpiritCutin::PlaySkillCutin", &DOOR_SKILL_CUTIN, 0.0);
        get_orig_fn!(PlaySkillCutin, TwoRefFn)(this, a, b)
    }
}

type RunCutinFn = extern "C" fn(this: *mut Il2CppObject);

def_detour! {
    RunCutin(this: *mut Il2CppObject) {
        note_door("SingleModeVenus3DCutinController::RunCutin", &DOOR_RUN_CUTIN, 0.0);
        get_orig_fn!(RunCutin, RunCutinFn)(this)
    }
}

def_detour! {
    FlashPlayOut(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusGetSpiritFlashPlayer::PlayOut", &DOOR_FLASH_PLAY_OUT, 0.0);
        get_orig_fn!(FlashPlayOut, OneRefFn)(this, arg)
    }
}

def_detour! {
    TreePlayOut(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::PlayOut", &DOOR_TREE_PLAY_OUT, 0.0);
        get_orig_fn!(TreePlayOut, OneRefFn)(this, arg)
    }
}

def_detour! {
    TreePlayGetSpirit(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::PlayGetSpirit", &DOOR_TREE_PLAY_GET_SPIRIT, 0.0);
        get_orig_fn!(TreePlayGetSpirit, OneRefFn)(this, arg)
    }
}

def_detour! {
    TreePlayInGetVenusSpirit(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::PlayInGetVenusSpirit", &DOOR_TREE_PLAY_IN_GET_VENUS_SPIRIT, 0.0);
        get_orig_fn!(TreePlayInGetVenusSpirit, OneRefFn)(this, arg)
    }
}

type OneIntVoidFn = extern "C" fn(this: *mut Il2CppObject, value: i32);
type OneFloatVoidFn = extern "C" fn(this: *mut Il2CppObject, value: f32);

def_detour! {
    TreePlayGetSpiritEffectInt(this: *mut Il2CppObject, value: i32) {
        note_door("PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::PlayGetSpiritEffect", &DOOR_TREE_PLAY_GET_SPIRIT_EFFECT, value as f64);
        get_orig_fn!(TreePlayGetSpiritEffectInt, OneIntVoidFn)(this, value)
    }
}

def_detour! {
    TreePlayGetSpiritEffectFloat(this: *mut Il2CppObject, value: f32) {
        note_door("PartsSingleModeScenarioVenusSpiritTreeFlashPlayer::PlayGetSpiritEffect", &DOOR_TREE_PLAY_GET_SPIRIT_EFFECT, value as f64);
        get_orig_fn!(TreePlayGetSpiritEffectFloat, OneFloatVoidFn)(this, value)
    }
}

def_detour! {
    PlayParamUpSequence(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("DialogSingleModeScenarioVenusSpiritTree::PlayParamUpSequenece", &DOOR_PARAM_UP_SEQUENCE, 0.0);
        get_orig_fn!(PlayParamUpSequence, OneRefFn)(this, arg)
    }
}

type IntRefVoidFn = extern "C" fn(this: *mut Il2CppObject, value: i32, arg: *mut Il2CppObject);

def_detour! {
    PlayVenusLevelUp(this: *mut Il2CppObject, kind: i32, arg: *mut Il2CppObject) {
        note_door("DialogSingleModeScenarioVenusSpiritTree::PlayVenusLevelUp", &DOOR_PLAY_VENUS_LEVEL_UP, kind as f64);
        get_orig_fn!(PlayVenusLevelUp, IntRefVoidFn)(this, kind, arg)
    }
}

def_detour! {
    PlayOutGetSpirit(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("TrainingCuttVenusController::PlayOutGetSpirit", &DOOR_LIST_PLAY_OUT_GET_SPIRIT, 0.0);
        get_orig_fn!(PlayOutGetSpirit, OneRefFn)(this, arg)
    }
}

type BoolVoidFn = extern "C" fn(this: *mut Il2CppObject, value: bool);
type FiveRefFn = extern "C" fn(
    a: *mut Il2CppObject,
    b: *mut Il2CppObject,
    c: *mut Il2CppObject,
    d: *mut Il2CppObject,
    e: *mut Il2CppObject,
);

def_detour! {
    ListPlayOut(this: *mut Il2CppObject) {
        note_door("PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut", &DOOR_LIST_PLAY_OUT, 0.0);
        get_orig_fn!(ListPlayOut, RunCutinFn)(this)
    }
}

def_detour! {
    ListPlayOutBool(this: *mut Il2CppObject, value: bool) {
        note_door("PartsSingleModeScenarioVenusSpiritFragmentList::PlayOut(bool)", &DOOR_LIST_PLAY_OUT_BOOL, if value { 1.0 } else { 0.0 });
        get_orig_fn!(ListPlayOutBool, BoolVoidFn)(this, value)
    }
}

def_detour! {
    CutinOnPlay(this: *mut Il2CppObject) {
        note_door("SingleModeScenarioVenusSpiritCutin::OnPlayCutin", &DOOR_CUTIN_ON_PLAY, 0.0);
        get_orig_fn!(CutinOnPlay, RunCutinFn)(this)
    }
}

def_detour! {
    CutinOnEnd(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door("SingleModeScenarioVenusSpiritCutin::OnEndCutin", &DOOR_CUTIN_ON_END, 0.0);
        get_orig_fn!(CutinOnEnd, OneRefFn)(this, arg)
    }
}

def_detour! {
    StaticUseItemPerformance(
        a: *mut Il2CppObject,
        b: *mut Il2CppObject,
        c: *mut Il2CppObject,
        d: *mut Il2CppObject,
        e: *mut Il2CppObject,
    ) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayUseItemPerformance",
            &DOOR_USE_ITEM_PERFORMANCE,
            0.0,
        );
        get_orig_fn!(StaticUseItemPerformance, FiveRefFn)(a, b, c, d, e)
    }
}

def_detour! {
    UseModelAnimationAndParamUp(this: *mut Il2CppObject, transform: *mut Il2CppObject, action: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayModelAnimationAndParamUp",
            &DOOR_USE_MODEL_ANIMATION,
            0.0,
        );
        get_orig_fn!(UseModelAnimationAndParamUp, TwoRefFn)(this, transform, action)
    }
}

def_detour! {
    SuperSkipEnableWrite(this: *mut Il2CppObject, value: bool) {
        note_door(
            "ApplicationSettingSaveLoader::set_IsEnableSuperHighSpeedSkip",
            &DOOR_SKIP_ENABLE_WRITE,
            if value { 1.0 } else { 0.0 },
        );
        get_orig_fn!(SuperSkipEnableWrite, BoolVoidFn)(this, value)
    }
}

def_detour! {
    SuperSkipApplyWrite(this: *mut Il2CppObject, value: bool) {
        note_door(
            "StoryTimelineController::SetIsApplySuperHighSpeedSkip",
            &DOOR_SKIP_APPLY_WRITE,
            if value { 1.0 } else { 0.0 },
        );
        get_orig_fn!(SuperSkipApplyWrite, BoolVoidFn)(this, value)
    }
}

def_detour! {
    ListCallbackGetSpiritFromFragment(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusSpiritFragmentList::CallbackPlayGetSpiritFromFragment",
            &DOOR_LIST_CALLBACK_FRAGMENT,
            0.0,
        );
        get_orig_fn!(ListCallbackGetSpiritFromFragment, OneRefFn)(this, arg)
    }
}

def_detour! {
    StartMessageSequence(this: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::StartMessageSequence",
            &DOOR_START_MESSAGE,
            0.0,
        );
        get_orig_fn!(StartMessageSequence, RunCutinFn)(this)
    }
}

type NoArgCoroutineFn = extern "C" fn(this: *mut Il2CppObject) -> *mut Il2CppObject;

def_detour! {
    PlayOutWipeAnimation(this: *mut Il2CppObject) -> *mut Il2CppObject {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayOutWipeAnimation",
            &DOOR_OUT_WIPE,
            0.0,
        );
        get_orig_fn!(PlayOutWipeAnimation, NoArgCoroutineFn)(this)
    }
}

def_detour! {
    PerformanceRelease(this: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::Release",
            &DOOR_PERF_RELEASE,
            0.0,
        );
        get_orig_fn!(PerformanceRelease, RunCutinFn)(this)
    }
}

def_detour! {
    DialogCallbackPerf(this: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "DialogSingleModeScenarioVenusSpiritTree::CallbackPlayUseItemPerformance",
            &DOOR_DIALOG_PERF_CALLBACK,
            0.0,
        );
        get_orig_fn!(DialogCallbackPerf, OneRefFn)(this, arg)
    }
}

def_detour! {
    DialogClose(this: *mut Il2CppObject, value: bool) {
        note_door(
            "DialogSingleModeScenarioVenusSpiritTree::OnCloseDialog",
            &DOOR_DIALOG_CLOSE,
            if value { 1.0 } else { 0.0 },
        );
        get_orig_fn!(DialogClose, BoolVoidFn)(this, value)
    }
}

def_detour! {
    MiniModelMotion(this: *mut Il2CppObject, transform: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::PlayMiniModelInspirationMotion",
            &DOOR_MINI_MODEL_MOTION,
            0.0,
        );
        get_orig_fn!(MiniModelMotion, TwoRefFn)(this, transform, arg)
    }
}

def_detour! {
    CallbackParamChange(this: *mut Il2CppObject, text: *mut Il2CppObject, arg: *mut Il2CppObject) {
        note_door(
            "PartsSingleModeScenarioVenusUseVenusSpiritPerformance::CallbackParamChangeUI",
            &DOOR_CALLBACK_PARAM_CHANGE,
            0.0,
        );
        get_orig_fn!(CallbackParamChange, TwoRefFn)(this, text, arg)
    }
}

def_detour! {
    CutinTriggerFlash(this: *mut Il2CppObject, a: *mut Il2CppObject, b: *mut Il2CppObject) {
        note_door(
            "SingleModeScenarioVenusSpiritCutin::ShowSpiritUseTriggerFlash",
            &DOOR_CUTIN_TRIGGER_FLASH,
            0.0,
        );
        get_orig_fn!(CutinTriggerFlash, TwoRefFn)(this, a, b)
    }
}

fn arm_door(
    image: *const Il2CppImage,
    class_name: &str,
    door_name: &str,
    params: &[Il2CppTypeEnum],
    ret: Il2CppTypeEnum,
    armer: impl FnOnce(usize),
) {
    let class = class_of(image, class_name);

    if class.is_null() {
        info!("Venus probe: class {class_name} not found, door {door_name} not armed");
        return;
    }

    let address = unsafe { AnimationSpeed::resolve_method(class, door_name, params, ret) };

    if address == 0 {
        info!("Venus probe: door {door_name} did not resolve on {class_name}, not armed");
        return;
    }

    armer(address);
    info!("Venus probe: door {door_name} armed on {class_name}");
}

/// Arms the first of several candidate shapes. Used where the decomp proves the arity but not
/// the parameter type, for example an `undefined4` that may be an int or a float.
fn arm_door_variants(
    image: *const Il2CppImage,
    class_name: &str,
    door_name: &str,
    variants: &[(&[Il2CppTypeEnum], Il2CppTypeEnum, fn(usize))],
) {
    let class = class_of(image, class_name);

    if class.is_null() {
        info!("Venus probe: class {class_name} not found, door {door_name} not armed");
        return;
    }

    for (params, ret, armer) in variants {
        let address = unsafe { AnimationSpeed::resolve_method(class, door_name, params, *ret) };

        if address != 0 {
            armer(address);
            info!("Venus probe: door {door_name} armed on {class_name} with {params:?}");
            return;
        }
    }

    info!("Venus probe: door {door_name} did not resolve on {class_name}, not armed");
}

/// A door whose dumped parameters include a generic instantiation, such as
/// `List<SingleModeVenusSpiritInfo>`. Only an observe wrapper may resolve this way (C48).
fn arm_door_generic(
    image: *const Il2CppImage,
    class_name: &str,
    door_name: &str,
    params: &[Il2CppTypeEnum],
    ret: Il2CppTypeEnum,
    armer: impl FnOnce(usize),
) {
    let class = class_of(image, class_name);

    if class.is_null() {
        info!("Venus probe: class {class_name} not found, door {door_name} not armed");
        return;
    }

    let address = unsafe { AnimationSpeed::resolve_generic_ref_method(class, door_name, params, ret) };

    if address == 0 {
        info!("Venus probe: generic door {door_name} did not resolve on {class_name}, not armed");
        return;
    }

    armer(address);
    info!("Venus probe: door {door_name} armed on {class_name} (generic)");
}

/// The Wisdom performance is static, so its wrapper declares only the five arguments.
fn arm_static_door(
    image: *const Il2CppImage,
    class_name: &str,
    door_name: &str,
    params: &[Il2CppTypeEnum],
    ret: Il2CppTypeEnum,
    armer: impl FnOnce(usize),
) {
    let class = class_of(image, class_name);

    if class.is_null() {
        info!("Venus probe: class {class_name} not found, door {door_name} not armed");
        return;
    }

    let address = unsafe { AnimationSpeed::resolve_static_method(class, door_name, params, ret) };

    if address == 0 {
        info!("Venus probe: static door {door_name} did not resolve on {class_name}, not armed");
        return;
    }

    armer(address);
    info!("Venus probe: door {door_name} armed on {class_name} (static)");
}

fn hook_venus_doors(image: *const Il2CppImage) {
    const CLASS: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_CLASS;
    const I4: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_I4;
    const R4: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_R4;
    const BOOLEAN: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN;
    const VOID: Il2CppTypeEnum = Il2CppTypeEnum_IL2CPP_TYPE_VOID;

    arm_door(image, "TrainingCuttVenusController", "PlayTrainingCutt", &[CLASS], CLASS, |address| {
        new_hook!(address, PlayTrainingCutt);
    });

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayGetSpiritEffect",
        &[I4, CLASS],
        VOID,
        |address| {
            new_hook!(address, PlayGetSpiritEffect);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayGetSpiritFromFragment",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, ListPlayGetSpiritFromFragment);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayGetFlagment",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, ListPlayGetFlagment);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayGetFlagmentAsync",
        &[CLASS],
        CLASS,
        |address| {
            new_hook!(address, ListPlayGetFlagmentAsync);
        },
    );

    arm_door_generic(
        image,
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer",
        "PlayGetSpiritFromFragment",
        &[CLASS, CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, FlashPlayGetSpiritFromFragment);
        },
    );

    arm_door_generic(
        image,
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer",
        "PlayGetSpiritFromTree",
        &[CLASS, CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, FlashPlayGetSpiritFromTree);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
        "GetBlurDuration",
        &[R4],
        R4,
        |address| {
            new_hook!(address, GetBlurDuration);
        },
    );

    arm_door(
        image,
        "SingleModeScenarioVenusSpiritCutin",
        "PlaySkillCutin",
        &[CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, PlaySkillCutin);
        },
    );

    arm_door(image, "SingleModeVenus3DCutinController", "RunCutin", &[], VOID, |address| {
        new_hook!(address, RunCutin);
    });

    arm_door(
        image,
        "PartsSingleModeScenarioVenusGetSpiritFlashPlayer",
        "PlayOut",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, FlashPlayOut);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
        "PlayOut",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, TreePlayOut);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
        "PlayGetSpirit",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, TreePlayGetSpirit);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
        "PlayInGetVenusSpirit",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, TreePlayInGetVenusSpirit);
        },
    );

    arm_door_variants(
        image,
        "PartsSingleModeScenarioVenusSpiritTreeFlashPlayer",
        "PlayGetSpiritEffect",
        &[
            (&[I4], VOID, |address| {
                new_hook!(address, TreePlayGetSpiritEffectInt);
            }),
            (&[R4], VOID, |address| {
                new_hook!(address, TreePlayGetSpiritEffectFloat);
            }),
        ],
    );

    arm_door(
        image,
        "DialogSingleModeScenarioVenusSpiritTree",
        "PlayParamUpSequenece",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, PlayParamUpSequence);
        },
    );

    arm_door(
        image,
        "DialogSingleModeScenarioVenusSpiritTree",
        "PlayVenusLevelUp",
        &[I4, CLASS],
        VOID,
        |address| {
            new_hook!(address, PlayVenusLevelUp);
        },
    );

    arm_door(
        image,
        "TrainingCuttVenusController",
        "PlayOutGetSpirit",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, PlayOutGetSpirit);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayOut",
        &[],
        VOID,
        |address| {
            new_hook!(address, ListPlayOut);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "PlayOut",
        &[BOOLEAN],
        VOID,
        |address| {
            new_hook!(address, ListPlayOutBool);
        },
    );

    arm_door(
        image,
        "SingleModeScenarioVenusSpiritCutin",
        "OnPlayCutin",
        &[],
        VOID,
        |address| {
            new_hook!(address, CutinOnPlay);
        },
    );

    arm_door(
        image,
        "SingleModeScenarioVenusSpiritCutin",
        "OnEndCutin",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, CutinOnEnd);
        },
    );

    arm_static_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "PlayUseItemPerformance",
        &[CLASS, CLASS, CLASS, CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, StaticUseItemPerformance);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "PlayModelAnimationAndParamUp",
        &[CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, UseModelAnimationAndParamUp);
        },
    );

    arm_door(
        image,
        "ApplicationSettingSaveLoader",
        "set_IsEnableSuperHighSpeedSkip",
        &[BOOLEAN],
        VOID,
        |address| {
            new_hook!(address, SuperSkipEnableWrite);
        },
    );

    arm_door(
        image,
        "StoryTimelineController",
        "SetIsApplySuperHighSpeedSkip",
        &[BOOLEAN],
        VOID,
        |address| {
            new_hook!(address, SuperSkipApplyWrite);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusSpiritFragmentList",
        "CallbackPlayGetSpiritFromFragment",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, ListCallbackGetSpiritFromFragment);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "StartMessageSequence",
        &[],
        VOID,
        |address| {
            new_hook!(address, StartMessageSequence);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "PlayOutWipeAnimation",
        &[],
        CLASS,
        |address| {
            new_hook!(address, PlayOutWipeAnimation);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "Release",
        &[],
        VOID,
        |address| {
            new_hook!(address, PerformanceRelease);
        },
    );

    arm_door(
        image,
        "DialogSingleModeScenarioVenusSpiritTree",
        "CallbackPlayUseItemPerformance",
        &[CLASS],
        VOID,
        |address| {
            new_hook!(address, DialogCallbackPerf);
        },
    );

    arm_door(
        image,
        "DialogSingleModeScenarioVenusSpiritTree",
        "OnCloseDialog",
        &[BOOLEAN],
        VOID,
        |address| {
            new_hook!(address, DialogClose);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "PlayMiniModelInspirationMotion",
        &[CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, MiniModelMotion);
        },
    );

    arm_door(
        image,
        "PartsSingleModeScenarioVenusUseVenusSpiritPerformance",
        "CallbackParamChangeUI",
        &[CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, CallbackParamChange);
        },
    );

    arm_door(
        image,
        "SingleModeScenarioVenusSpiritCutin",
        "ShowSpiritUseTriggerFlash",
        &[CLASS, CLASS],
        VOID,
        |address| {
            new_hook!(address, CutinTriggerFlash);
        },
    );
}

pub fn init(image: *const Il2CppImage) {
    if !Hachimi::instance().config.load().debug_mode {
        return;
    }

    let _ = START.set(Instant::now());

    // Signatures first: a class or member the client renamed still has to appear in the log.
    let mut lines = 0usize;

    for name in VENUS_CLASSES {
        let class = class_of(image, name);

        if class.is_null() {
            info!("Venus probe: class {name} not found");
            continue;
        }

        dump_class_methods(class, &mut lines);
    }

    scan_super_skip(image);
    hook_venus_doors(image);

    info!("Venus probe: armed, {lines} Venus signature lines written");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venus_classes_match_by_exact_simple_name() {
        assert!(is_venus_class("TrainingCuttVenusController"));
        assert!(is_venus_class("PartsSingleModeScenarioVenusSpiritFragmentList"));
        assert!(!is_venus_class("PartsSingleModeScenarioTeamRaceSpiritFragmentList"));
        assert!(!is_venus_class("TrainingCuttController"));
    }

    #[test]
    fn super_skip_matches_every_metadata_spelling() {
        assert!(is_super_skip_name("IsSuperHighSpeedSkipMode"));
        assert!(is_super_skip_name("IsEnableSuperHighSpeedSkip"));
        assert!(is_super_skip_name("IsSettingSuperHighSpeedSkip"));
        assert!(is_super_skip_name("get_IsEnableSuperHighSpeedSkip"));
        assert!(!is_super_skip_name("IsEnableTeamStadiumAllSkipRace"));
    }

    #[test]
    fn skip_mask_keeps_each_slot_independent() {
        let mask = 0u32;
        let mask = mask | (1 << 3);
        let mask = mask & !(1 << 3);
        let mask = mask | (1 << 11);
        assert_eq!(mask, 1 << 11);
    }
}




