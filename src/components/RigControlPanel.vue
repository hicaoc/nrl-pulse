<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useRigStore } from "@/stores/rig";
import RealisticRigFaceplate from "@/components/RealisticRigFaceplate.vue";
import DotMatrixFrequency from "@/components/DotMatrixFrequency.vue";
import { RIG_PROFILES, getRigProfileById } from "@/lib/rig/catalog";
import { tuneFrequency } from "@/lib/rig/civCodec";
import {
  formatHexByte,
  RigMeterMath,
  type RigBandPreset,
  type RigOption,
  type RigPttPolicy,
  type RigSliderKind,
  type RigToggleKind,
  type RigUiSkin,
  type RigUserConfig,
} from "@/lib/rig/models";

const props = defineProps<{
  language: "zh" | "en";
  currentGroupId: number;
  currentGroupName: string;
  nrlConnected: boolean;
  isTransmitting: boolean;
  activeSpeaker: string;
  privateGroups: Array<{ id: number; name: string }>;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "switch-group", groupId: number): void;
  (e: "ptt-down"): void;
  (e: "ptt-up"): void;
}>();

const rig = useRigStore();
const zh = computed(() => props.language === "zh");

const showConfigModal = ref(false);
const showSkinModal = ref(false);
const showFavoritesModal = ref(false);
const showKeypadModal = ref(false);
const showSerialConsole = ref(true);
const FREQ_THROTTLE_MS = 200;

const tuningSegment = ref<"MHz" | "kHz" | "Hz">("kHz");
const freqPreviewHz = ref<number | null>(null);
const displayedFrequencyHz = computed(() => freqPreviewHz.value ?? rig.state.frequencyHz);
const rawInput = ref("");

let lastSentHz = 0;
let lastSentAtMs = 0;
let wheelFlushTimer: ReturnType<typeof setTimeout> | null = null;
let freqDragActive = false;
let freqDragStartX = 0;
let freqDragPrevX = 0;
let freqDragAccum = 0;
let freqDragMoved = false;
const keypadInput = ref("");
const modelDropdownExpanded = ref(false);
const RIG_PTT_HOLD_THRESHOLD_MS = 400;
const optimisticTx = ref(false);
const optimisticStop = ref(false);
let optimisticTxTimer: ReturnType<typeof setTimeout> | null = null;
let optimisticStopTimer: ReturnType<typeof setTimeout> | null = null;
let pttDownAtMs = 0;
let pttStartedFromIdle = false;
let pttPointerId: number | null = null;

const draftCivHex = ref(formatHexByte(rig.config.civAddress));
const draftCtrlHex = ref(formatHexByte(rig.config.controllerAddress));
const draftBaud = ref(rig.config.baudRate);
const draftPttPolicy = ref<RigPttPolicy>(rig.config.pttPolicy);
const draftPollMs = ref(rig.config.pollIntervalMs);
const draftFilterEcho = ref(rig.config.filterEcho);
const draftDemoMode = ref(rig.config.demoMode);

watch(
  () => [rig.config.selectedProfileId, rig.config.civAddress, rig.config.controllerAddress, rig.config.baudRate, rig.config.pttPolicy, rig.config.pollIntervalMs, rig.config.filterEcho, rig.config.demoMode],
  () => {
    draftCivHex.value = formatHexByte(rig.config.civAddress);
    draftCtrlHex.value = formatHexByte(rig.config.controllerAddress);
    draftBaud.value = rig.config.baudRate;
    draftPttPolicy.value = rig.config.pttPolicy;
    draftPollMs.value = rig.config.pollIntervalMs;
    draftFilterEcho.value = rig.config.filterEcho;
    draftDemoMode.value = rig.config.demoMode;
  },
);

const isPrivateRoom = computed(() => props.currentGroupId >= 1 && props.currentGroupId <= 3);
const needsPrivateRoom = computed(() => !rig.config.demoMode && rig.state.transport === "NRL_COM" && !isPrivateRoom.value);
const realTx = computed(() => (rig.config.demoMode ? rig.state.isTransmitting : props.isTransmitting || rig.state.isTransmitting));
const visualTx = computed(() => !optimisticStop.value && (realTx.value || optimisticTx.value));
const activeProfile = computed(() => getRigProfileById(rig.config.selectedProfileId));

function clearOptimisticTimers() {
  if (optimisticTxTimer !== null) {
    clearTimeout(optimisticTxTimer);
    optimisticTxTimer = null;
  }
  if (optimisticStopTimer !== null) {
    clearTimeout(optimisticStopTimer);
    optimisticStopTimer = null;
  }
}

watch([realTx, () => rig.config.demoMode], () => {
  clearOptimisticTimers();
  optimisticTx.value = false;
  optimisticStop.value = false;
});

watch(showConfigModal, () => {
  modelDropdownExpanded.value = false;
});

const connLabel = computed(() => {
  switch (rig.state.connection) {
    case "CONNECTED": return zh.value ? "已连接" : "Connected";
    case "CONNECTING": return zh.value ? "连接中" : "Connecting";
    case "ERROR": return zh.value ? "异常" : "Error";
    default: return zh.value ? "未启动" : "Detached";
  }
});

const shortPttTag = computed(() => {
  if (rig.config.demoMode) return zh.value ? "模拟PTT" : "Demo PTT";
  if (rig.state.protocol === "YAESU_JSON_GATEWAY") return zh.value ? "网关PTT" : "GW PTT";
  if (rig.state.capabilities.supportsSoftPtt && rig.config.pttPolicy === "CIV_AND_NRL") {
    return zh.value ? "CI-V软PTT" : "CI-V PTT";
  }
  return zh.value ? "硬件PTT" : "HW PTT";
});

const headerStatusText = computed(() => {
  if (visualTx.value) return zh.value ? `发射中 · ${shortPttTag.value}` : `TX · ${shortPttTag.value}`;
  if (props.activeSpeaker) return zh.value ? `来话 ${props.activeSpeaker}` : `RX ${props.activeSpeaker}`;
  return `${connLabel.value} · ${shortPttTag.value}`;
});

const txMeters = computed(() =>
  rig.state.capabilities.meters.filter((m) => m !== "S_METER" && m !== "COMP"),
);

const sMeterProgress = computed(() => {
  if (rig.state.protocol === "YAESU_JSON_GATEWAY") {
    return Math.min(100, Math.max(0, (rig.state.sMeterRaw / 15) * 100));
  }
  return Math.min(100, Math.max(0, (rig.state.sMeterRaw / 241) * 100));
});

const visibleToggles = computed(() =>
  rig.state.capabilities.toggles.filter((t) => t !== "DATA" && t !== "SPLIT"),
);

function clearFreqFlushTimer() {
  if (wheelFlushTimer !== null) {
    clearTimeout(wheelFlushTimer);
    wheelFlushTimer = null;
  }
}

function flushFreqPreview() {
  clearFreqFlushTimer();
  const finalHz = freqPreviewHz.value;
  if (finalHz !== null && finalHz !== lastSentHz) {
    rig.dispatchCommand("frequency", String(finalHz));
    lastSentHz = finalHz;
    lastSentAtMs = performance.now();
  }
  freqPreviewHz.value = null;
}

function applyThrottledFreqStep(
  segment: "MHz" | "kHz" | "Hz",
  totalSteps: number,
  scheduleTrailingFlush: boolean,
) {
  if (totalSteps === 0) return;
  const base = freqPreviewHz.value ?? rig.state.frequencyHz;
  if (freqPreviewHz.value === null) {
    lastSentHz = base;
    lastSentAtMs = performance.now();
  }
  const nextHz = tuneFrequency(
    base,
    segment,
    totalSteps,
    rig.state.frequencyMinHz,
    rig.state.frequencyMaxHz,
  );
  freqPreviewHz.value = nextHz;
  const now = performance.now();
  if (now - lastSentAtMs >= FREQ_THROTTLE_MS && nextHz !== lastSentHz) {
    rig.dispatchCommand("frequency", String(nextHz));
    lastSentHz = nextHz;
    lastSentAtMs = now;
  }
  if (scheduleTrailingFlush) {
    clearFreqFlushTimer();
    wheelFlushTimer = setTimeout(() => {
      flushFreqPreview();
    }, FREQ_THROTTLE_MS);
  }
}

function stepImmediate(seg: "MHz" | "kHz" | "Hz", delta: number) {
  tuningSegment.value = seg;
  const base = freqPreviewHz.value ?? rig.state.frequencyHz;
  clearFreqFlushTimer();
  freqPreviewHz.value = null;
  const nextHz = tuneFrequency(
    base,
    seg,
    delta,
    rig.state.frequencyMinHz,
    rig.state.frequencyMaxHz,
  );
  rig.dispatchCommand("frequency", String(nextHz));
  lastSentHz = nextHz;
  lastSentAtMs = performance.now();
}

function handleWheelTune(deltaSteps: number) {
  applyThrottledFreqStep(tuningSegment.value, deltaSteps, true);
}

function onFreqPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  freqDragActive = true;
  freqDragMoved = false;
  freqDragStartX = event.clientX;
  freqDragPrevX = event.clientX;
  freqDragAccum = 0;
}

function onFreqPointerMove(event: PointerEvent) {
  if (!freqDragActive) return;
  const dxFromStart = event.clientX - freqDragStartX;
  if (!freqDragMoved) {
    if (Math.abs(dxFromStart) < 4) return;
    freqDragMoved = true;
    clearFreqFlushTimer();
    const base = freqPreviewHz.value ?? rig.state.frequencyHz;
    freqPreviewHz.value = base;
    lastSentHz = base;
    lastSentAtMs = performance.now();
    (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  }
  const dx = event.clientX - freqDragPrevX;
  freqDragPrevX = event.clientX;
  freqDragAccum += dx / 20;
  if (Math.abs(freqDragAccum) >= 1) {
    const steps = Math.trunc(freqDragAccum);
    freqDragAccum -= steps;
    applyThrottledFreqStep(tuningSegment.value, steps, false);
  }
}

function onFreqPointerUp() {
  if (!freqDragActive) return;
  const didDrag = freqDragMoved;
  freqDragActive = false;
  freqDragMoved = false;
  freqDragAccum = 0;
  if (didDrag) {
    flushFreqPreview();
  }
}

onBeforeUnmount(() => {
  flushFreqPreview();
  clearOptimisticTimers();
});

function selectBand(band: RigBandPreset) {
  rig.dispatchCommand("frequency", String(band.frequencyHz));
  if (rig.state.modes.some((m) => m.toLowerCase() === band.defaultMode.toLowerCase())) {
    rig.dispatchCommand("mode", band.defaultMode);
  }
}

function openKeypad() {
  keypadInput.value = String(rig.state.frequencyHz);
  showKeypadModal.value = true;
}

function confirmKeypad() {
  const hz = Number(keypadInput.value.replace(/[^0-9]/g, ""));
  if (Number.isFinite(hz) && hz >= rig.state.frequencyMinHz && hz <= rig.state.frequencyMaxHz) {
    rig.dispatchCommand("frequency", String(hz));
    showKeypadModal.value = false;
  }
}

function nextOption(options: RigOption[], currentCode: number): RigOption | null {
  if (!options.length) return null;
  const idx = options.findIndex((o) => o.code === currentCode);
  return options[(idx + 1) % options.length];
}

function toggleLabel(kind: RigToggleKind): string {
  const caps = rig.state.capabilities;
  if (kind === "PREAMP") {
    const cur = caps.preampOptions.find((o) => o.code === rig.state.preampCode) ?? caps.preampOptions[0];
    return !cur || cur.label === "OFF" ? "PRE: OFF" : cur.label;
  }
  if (kind === "ATT") {
    const cur = caps.attOptions.find((o) => o.code === rig.state.attCode) ?? caps.attOptions[0];
    return !cur || cur.label === "OFF" ? "ATT: OFF" : `ATT ${cur.label}`;
  }
  if (kind === "AGC") {
    const cur = caps.agcOptions.find((o) => o.code === rig.state.agcCode) ?? caps.agcOptions[0];
    return `AGC ${cur?.label ?? ""}`;
  }
  if (kind === "TUNER") return rig.state.tunerOn ? "ATU ON" : "ATU OFF";
  if (kind === "BK_IN") return "BK-IN";
  return kind;
}

function isToggleActive(kind: RigToggleKind): boolean {
  switch (kind) {
    case "PREAMP": return rig.state.preampCode !== 0;
    case "ATT": return rig.state.attCode !== 0;
    case "AGC": return true;
    case "NB": return rig.state.nbOn;
    case "NR": return rig.state.nrOn;
    case "ANF": return rig.state.anfOn;
    case "COMP": return rig.state.compOn;
    case "VOX": return rig.state.voxOn;
    case "BK_IN": return rig.state.bkInOn;
    case "TUNER": return rig.state.tunerOn;
    default: return false;
  }
}

function onClickToggle(kind: RigToggleKind) {
  const caps = rig.state.capabilities;
  if (kind === "PREAMP") {
    const next = nextOption(caps.preampOptions, rig.state.preampCode);
    if (next) rig.dispatchCommand("toggle", kind, String(next.code));
  } else if (kind === "ATT") {
    const next = nextOption(caps.attOptions, rig.state.attCode);
    if (next) rig.dispatchCommand("toggle", kind, String(next.code));
  } else if (kind === "AGC") {
    const next = nextOption(caps.agcOptions, rig.state.agcCode);
    if (next) rig.dispatchCommand("toggle", kind, String(next.code));
  } else if (kind === "TUNER") {
    rig.dispatchCommand("toggle", kind, rig.state.tunerOn ? "0" : "1");
  } else {
    rig.dispatchCommand("toggle", kind, isToggleActive(kind) ? "0" : "1");
  }
}

function sliderLabel(kind: RigSliderKind): string {
  if (zh.value) {
    return {
      RF_POWER: "功率",
      AF_GAIN: "音量",
      RF_GAIN: "RF增益",
      SQL: "静噪",
      MIC_GAIN: "话筒",
      NR_LEVEL: "NR强度",
    }[kind];
  }
  return {
    RF_POWER: "PWR",
    AF_GAIN: "AF",
    RF_GAIN: "RF",
    SQL: "SQL",
    MIC_GAIN: "MIC",
    NR_LEVEL: "NR LVL",
  }[kind];
}

function sliderValue(kind: RigSliderKind): number {
  switch (kind) {
    case "RF_POWER": return rig.state.rfPowerPct;
    case "AF_GAIN": return rig.state.afGainPct;
    case "RF_GAIN": return rig.state.rfGainPct;
    case "SQL": return rig.state.sqlPct;
    case "MIC_GAIN": return rig.state.micGainPct;
    case "NR_LEVEL": return rig.state.nrLevelPct;
  }
}

function sliderText(kind: RigSliderKind): string {
  const v = sliderValue(kind);
  if (kind === "RF_POWER") return `${v}% (${Math.round((v * rig.state.maxPowerWatts) / 100)}W)`;
  return `${v}%`;
}

function sendRaw() {
  if (!rawInput.value.trim()) return;
  rig.dispatchCommand("raw", rawInput.value.trim());
}

function saveRigConfig() {
  const civ = parseInt(draftCivHex.value, 16);
  const ctrl = parseInt(draftCtrlHex.value, 16);
  const profile = activeProfile.value;
  const next: RigUserConfig = {
    selectedProfileId: profile.id,
    civAddress: Number.isFinite(civ) ? Math.max(0x01, Math.min(0xef, civ)) : profile.defaultCivAddress,
    controllerAddress: Number.isFinite(ctrl) ? Math.max(0x01, Math.min(0xef, ctrl)) : 0xe0,
    baudRate: draftBaud.value,
    pttPolicy: profile.capabilities.supportsSoftPtt ? draftPttPolicy.value : "HARDWARE_ONLY",
    pollIntervalMs: draftPollMs.value,
    filterEcho: draftFilterEcho.value,
    uiSkin: rig.config.uiSkin,
    demoMode: draftDemoMode.value,
  };
  rig.updateConfig(next);
  showConfigModal.value = false;
}

function chooseSkin(skin: RigUiSkin) {
  rig.selectSkin(skin);
  showSkinModal.value = false;
}

function triggerPttStart() {
  clearOptimisticTimers();
  optimisticStop.value = false;
  optimisticTx.value = true;
  optimisticTxTimer = setTimeout(() => {
    optimisticTx.value = false;
    optimisticTxTimer = null;
  }, 450);
  if (rig.config.demoMode) rig.dispatchCommand("softPtt", "true");
  else emit("ptt-down");
}

function triggerPttStop() {
  clearOptimisticTimers();
  optimisticTx.value = false;
  optimisticStop.value = true;
  optimisticStopTimer = setTimeout(() => {
    optimisticStop.value = false;
    optimisticStopTimer = null;
  }, 450);
  if (rig.config.demoMode) rig.dispatchCommand("softPtt", "false");
  else emit("ptt-up");
}

function onPttPointerDown(event: PointerEvent) {
  if (event.button !== 0 && event.pointerType === "mouse") return;
  if (visualTx.value) {
    pttStartedFromIdle = false;
    pttPointerId = null;
    triggerPttStop();
    return;
  }
  pttStartedFromIdle = true;
  pttDownAtMs = performance.now();
  pttPointerId = event.pointerId;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  triggerPttStart();
}

function onPttPointerUp(event: PointerEvent) {
  if (!pttStartedFromIdle || (pttPointerId !== null && event.pointerId !== pttPointerId)) return;
  const elapsed = performance.now() - pttDownAtMs;
  pttStartedFromIdle = false;
  pttPointerId = null;
  if (elapsed >= RIG_PTT_HOLD_THRESHOLD_MS) {
    triggerPttStop();
  }
}

function onPttPointerCancel(event: PointerEvent) {
  if (!pttStartedFromIdle || (pttPointerId !== null && event.pointerId !== pttPointerId)) return;
  pttStartedFromIdle = false;
  pttPointerId = null;
  triggerPttStop();
}

function fmtLogTime(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}
</script>

<template>
  <section class="rig-shell">
    <RealisticRigFaceplate
      v-if="rig.config.uiSkin === 'REALISTIC_PANEL'"
      :language="language"
      :current-group-id="currentGroupId"
      :current-group-name="currentGroupName"
      :nrl-connected="nrlConnected"
      :is-transmitting="visualTx"
      :active-speaker="activeSpeaker"
      :needs-private-room="needsPrivateRoom"
      :show-serial-console="showSerialConsole"
      :raw-input="rawInput"
      @close="emit('close')"
      @switch-group="(id) => emit('switch-group', id)"
      @open-config="showConfigModal = true"
      @open-skin="showSkinModal = true"
      @open-favorites="showFavoritesModal = true"
      @open-keypad="openKeypad"
      @toggle-console="showSerialConsole = !showSerialConsole"
      @update:raw-input="(v) => rawInput = v"
      @send-raw="sendRaw"
      @ptt-down="triggerPttStart"
      @ptt-up="triggerPttStop"
    />

    <template v-else>
    <!-- 私有房间提醒（演示模式下不占空间显示横幅） -->
    <div v-if="!rig.config.demoMode && needsPrivateRoom" class="rig-banner">
      <div class="rig-banner-text">
        <strong>{{ zh ? "串口透传 (Type=12) 仅在个人私有房间 1 / 2 / 3 内转发" : "COM passthrough (Type=12) only forwards inside private rooms 1 / 2 / 3" }}</strong>
        <span v-if="!nrlConnected">{{ zh ? "当前 NRL 未连接，可先开启离线演示体验。" : "NRL is disconnected. Try Demo Mode first." }}</span>
        <span v-else>{{ zh ? `当前房间：${currentGroupName || "未选择"} (#${currentGroupId})` : `Current room: ${currentGroupName || "None"} (#${currentGroupId})` }}</span>
      </div>
      <div class="rig-banner-actions">
        <button class="ghost-btn compact-ghost" @click="rig.setDemoMode(true)">
          {{ zh ? "离线演示" : "Demo" }}
        </button>
        <button
          v-for="id in [1, 2, 3]"
          :key="id"
          class="ghost-btn compact-ghost"
          @click="emit('switch-group', id)"
        >
          {{ zh ? `私有${id}` : `P${id}` }}
        </button>
      </div>
    </div>

    <!-- 顶部电台信息与工具栏 -->
    <header class="card rig-header">
      <div class="rig-title-group">
        <div class="rig-brand-badge">RIG</div>
        <div>
          <div class="rig-title-row">
            <strong>{{ rig.state.brandName }} {{ rig.state.modelName }}</strong>
            <span v-if="rig.state.protocol === 'ICOM_CIV'" class="rig-addr-pill">
              0x{{ formatHexByte(rig.config.civAddress) }}
            </span>
          </div>
          <div class="rig-status-row">
            <span class="rig-dot" :data-state="visualTx ? 'TX' : activeSpeaker ? 'RX' : rig.state.connection"></span>
            <span class="rig-txrx-pill" :class="{ tx: visualTx, rx: !visualTx && !!activeSpeaker }">
              {{ visualTx ? "TX" : "RX" }}
            </span>
            <span v-if="rig.config.demoMode" class="rig-demo-pill">DEMO</span>
            <span class="rig-status-text" :class="{ tx: visualTx, rx: !visualTx && !!activeSpeaker }">
              {{ headerStatusText }}
            </span>
          </div>
        </div>
      </div>

      <div class="rig-header-actions">
        <button
          class="ghost-btn compact-ghost"
          :class="{ 'status-connected': rig.config.demoMode }"
          @click="rig.setDemoMode(!rig.config.demoMode)"
        >
          {{ zh ? "演示" : "Demo" }}
        </button>
        <button class="ghost-btn compact-ghost" @click="showSkinModal = true">
          {{ zh ? "皮肤" : "Skin" }}
        </button>
        <button class="ghost-btn compact-ghost" @click="showFavoritesModal = true">
          {{ zh ? "收藏" : "Fav" }}
        </button>
        <button
          class="ghost-btn compact-ghost"
          :class="{ 'status-connected': showSerialConsole }"
          @click="showSerialConsole = !showSerialConsole"
        >
          HEX
        </button>
        <button class="ghost-btn compact-ghost" @click="rig.dispatchCommand('sync')">
          {{ zh ? "同步" : "Sync" }}
        </button>
        <button class="ghost-btn compact-ghost" @click="showConfigModal = true">
          {{ zh ? "机型 / 参数" : "Model / CI-V" }}
        </button>
        <button class="ghost-btn compact-ghost" @click="emit('close')">
          {{ zh ? "返回" : "Back" }}
        </button>
      </div>
    </header>

    <div v-if="rig.state.lastError" class="rig-error">{{ rig.state.lastError }}</div>

    <!-- 主控制双栏 -->
    <div class="rig-grid">
      <!-- 左栏：频率、表头、波段/模式 -->
      <div class="rig-col">
        <article class="card rig-card">
          <div class="rig-vfo-head">
            <div class="rig-vfo-tags">
              <span class="rig-pill blue">VFO {{ rig.state.activeVfo }}</span>
              <span class="rig-pill amber">
                {{ rig.state.mode }}{{ rig.state.dataMode ? "-D" : "" }}
                <template v-if="rig.state.capabilities.supportsFilterSelect"> · FIL{{ rig.state.filterIndex }}</template>
              </span>
              <span v-if="rig.state.splitOn" class="rig-pill red">SPLIT</span>
            </div>
            <span v-if="rig.state.capabilities.supportsVfoControl || rig.state.capabilities.supportsDualVfoRead" class="rig-vfob-text">
              B {{ (rig.state.vfoBHz / 1e6).toFixed(6) }} {{ rig.state.vfoBMode }}
            </span>
          </div>

          <div
            class="rig-freq-screen"
            :title="zh ? '滚轮或左右拖动调频，按住 Shift 10 倍步进' : 'Scroll or drag horizontally to tune (Shift x10)'"
            @pointerdown="onFreqPointerDown"
            @pointermove="onFreqPointerMove"
            @pointerup="onFreqPointerUp"
            @pointercancel="onFreqPointerUp"
          >
            <DotMatrixFrequency
              :frequency-hz="displayedFrequencyHz"
              main-color="#ffc200"
              :tuning-segment="tuningSegment"
              :right-aligned="false"
              @select-segment="(seg) => tuningSegment = seg"
              @wheel-tune="handleWheelTune"
            />
          </div>

          <div class="rig-divider"></div>

          <div class="rig-meter-row">
            <div class="rig-meter">
              <div class="rig-meter-head">
                <span>S-METER</span>
                <strong class="ok">{{ rig.state.sMeterLabel }}</strong>
              </div>
              <div class="rig-meter-track">
                <div class="rig-meter-fill ok" :style="{ width: sMeterProgress + '%' }"></div>
              </div>
            </div>
            <span v-if="rig.state.capabilities.supportsSqlStatus" class="rig-sql-badge" :class="{ open: rig.state.sqlOpen }">
              {{ rig.state.sqlOpen ? (zh ? "SQL 开" : "SQL OPEN") : (zh ? "SQL 闭" : "SQL SHUT") }}
            </span>
          </div>

          <div v-if="txMeters.length" class="rig-tx-meters">
            <div v-for="m in txMeters.slice(0, 3)" :key="m" class="rig-meter">
              <template v-if="m === 'POWER'">
                <div class="rig-meter-head">
                  <span>PWR</span>
                  <strong class="amber">{{ Math.round((rig.state.powerPct * rig.state.maxPowerWatts) / 100) }}W</strong>
                </div>
                <div class="rig-meter-track">
                  <div class="rig-meter-fill amber" :style="{ width: Math.min(100, rig.state.powerPct) + '%' }"></div>
                </div>
              </template>
              <template v-else-if="m === 'SWR'">
                <div class="rig-meter-head">
                  <span>SWR</span>
                  <strong :class="!Number.isFinite(RigMeterMath.normalizeSwr(rig.state.swr)) || RigMeterMath.normalizeSwr(rig.state.swr) >= 3.0 ? 'danger' : RigMeterMath.normalizeSwr(rig.state.swr) >= 2.0 ? 'amber' : 'cool'">{{ RigMeterMath.formatSwr(rig.state.swr) }}</strong>
                </div>
                <div class="rig-meter-track">
                  <div
                    class="rig-meter-fill"
                    :class="!Number.isFinite(RigMeterMath.normalizeSwr(rig.state.swr)) || RigMeterMath.normalizeSwr(rig.state.swr) >= 3.0 ? 'danger' : RigMeterMath.normalizeSwr(rig.state.swr) >= 2.0 ? 'amber' : 'cool'"
                    :style="{ width: (RigMeterMath.swrProgress(rig.state.swr) * 100) + '%' }"
                  ></div>
                </div>
              </template>
              <template v-else-if="m === 'ALC'">
                <div class="rig-meter-head">
                  <span>ALC</span>
                  <strong class="cool">{{ rig.state.alcPct }}%</strong>
                </div>
                <div class="rig-meter-track">
                  <div class="rig-meter-fill cool" :style="{ width: Math.min(100, rig.state.alcPct) + '%' }"></div>
                </div>
              </template>
              <template v-else-if="m === 'VD'">
                <div class="rig-meter-head">
                  <span>VD</span>
                  <strong class="cool">{{ ((rig.state.vdRaw / 241) * 16).toFixed(1) }}V</strong>
                </div>
                <div class="rig-meter-track">
                  <div class="rig-meter-fill cool" :style="{ width: Math.min(100, (rig.state.vdRaw / 241) * 100) + '%' }"></div>
                </div>
              </template>
              <template v-else-if="m === 'ID'">
                <div class="rig-meter-head">
                  <span>ID</span>
                  <strong class="amber">{{ ((rig.state.idRaw / 241) * 25).toFixed(1) }}A</strong>
                </div>
                <div class="rig-meter-track">
                  <div class="rig-meter-fill amber" :style="{ width: Math.min(100, (rig.state.idRaw / 241) * 100) + '%' }"></div>
                </div>
              </template>
            </div>
          </div>
        </article>

        <!-- 独立调频与 VFO 操控卡片 -->
        <article class="card rig-card">
          <div class="rig-step-row">
            <div
              v-for="seg in (['MHz', 'kHz', 'Hz'] as const)"
              :key="seg"
              class="rig-step-group"
              :class="{ active: tuningSegment === seg }"
            >
              <button @click="stepImmediate(seg, -1)">−</button>
              <span @click="tuningSegment = seg">{{ seg }}</span>
              <button @click="stepImmediate(seg, 1)">+</button>
            </div>
          </div>

          <div class="rig-vfob-row">
            <div class="rig-mini-actions">
              <template v-if="rig.state.capabilities.supportsVfoControl || rig.state.capabilities.supportsDualVfoRead">
                <button class="rig-chip" @click="rig.dispatchCommand('vfo', 'SWAP')">A/B</button>
                <button class="rig-chip" @click="rig.dispatchCommand('vfo', 'EQ')">A=B</button>
                <button
                  v-if="rig.state.capabilities.supportsSplit"
                  class="rig-chip"
                  :class="{ active: rig.state.splitOn, danger: rig.state.splitOn }"
                  @click="rig.dispatchCommand('split', String(!rig.state.splitOn))"
                >SPLIT</button>
              </template>
            </div>
            <button class="ghost-btn compact-ghost" @click="openKeypad">
              {{ zh ? "直输频率" : "Keypad" }}
            </button>
          </div>
        </article>

        <article class="card rig-card">
          <div class="rig-sublabel">{{ zh ? "波段" : "Bands" }}</div>
          <div class="rig-chips">
            <button
              v-for="band in rig.state.bands"
              :key="band.label"
              class="rig-chip"
              :class="{ active: Math.abs(rig.state.frequencyHz - band.frequencyHz) < 500_000 }"
              @click="selectBand(band)"
            >{{ band.label }}</button>
          </div>
          <div class="rig-sublabel" style="margin-top: 8px">{{ zh ? "模式" : "Modes" }}</div>
          <div class="rig-chips">
            <button
              v-for="mode in rig.state.modes"
              :key="mode"
              class="rig-chip"
              :class="{ active: rig.state.mode.toLowerCase() === mode.toLowerCase() }"
              @click="rig.dispatchCommand('mode', mode)"
            >{{ mode }}</button>
            <button
              v-if="rig.state.capabilities.supportsDataMode"
              class="rig-chip"
              :class="{ active: rig.state.dataMode }"
              @click="rig.dispatchCommand('toggle', 'DATA', rig.state.dataMode ? '0' : '1')"
            >DATA</button>
            <template v-if="rig.state.capabilities.supportsFilterSelect">
              <button
                v-for="fil in [1, 2, 3]"
                :key="fil"
                class="rig-chip"
                :class="{ active: rig.state.filterIndex === fil }"
                @click="rig.dispatchCommand('mode', rig.state.mode, String(fil))"
              >FIL{{ fil }}</button>
            </template>
          </div>
        </article>
      </div>

      <!-- 右栏：功能开关、滑块、串口 HEX 终端 -->
      <div class="rig-col">
        <article v-if="visibleToggles.length || rig.state.capabilities.supportsPowerControl" class="card rig-card">
          <div class="rig-card-head">
            <span class="rig-sublabel">{{ zh ? "功能开关" : "Functions" }}</span>
            <div v-if="rig.state.capabilities.supportsPowerControl" class="rig-mini-actions">
              <button class="rig-chip ok" :class="{ active: rig.state.rigPowerOn === true }" @click="rig.dispatchCommand('power', 'true')">
                {{ zh ? "开机" : "PWR ON" }}
              </button>
              <button class="rig-chip danger" :class="{ active: rig.state.rigPowerOn === false }" @click="rig.dispatchCommand('power', 'false')">
                {{ zh ? "关机" : "PWR OFF" }}
              </button>
            </div>
          </div>
          <div class="rig-chips">
            <template v-for="toggle in visibleToggles" :key="toggle">
              <button
                class="rig-chip"
                :class="{ active: isToggleActive(toggle) }"
                @click="onClickToggle(toggle)"
              >{{ toggleLabel(toggle) }}</button>
              <button
                v-if="toggle === 'TUNER'"
                class="rig-chip amber"
                :class="{ active: rig.state.tuningActive }"
                @click="rig.dispatchCommand('toggle', 'TUNER', '2')"
              >{{ rig.state.tuningActive ? (zh ? "调谐中..." : "TUNING...") : "TUNE" }}</button>
            </template>
          </div>
        </article>

        <article v-if="rig.state.capabilities.sliders.length" class="card rig-card">
          <div class="rig-sublabel">{{ zh ? "电平与增益" : "Levels & Gain" }}</div>
          <div class="rig-sliders">
            <label v-for="slider in rig.state.capabilities.sliders" :key="slider" class="rig-slider-row">
              <span>{{ sliderLabel(slider) }}</span>
              <input
                type="range"
                min="0"
                max="100"
                :value="sliderValue(slider)"
                @input="rig.dispatchCommand('slider', slider, ($event.target as HTMLInputElement).value)"
              />
              <strong>{{ sliderText(slider) }}</strong>
            </label>
          </div>
        </article>

        <article v-if="showSerialConsole" class="card rig-card rig-console-card">
          <div class="rig-card-head">
            <div>
              <span class="rig-sublabel">{{ zh ? "串口透传调试终端" : "Serial Console" }}</span>
              <small class="rig-bytes">TX {{ rig.state.txBytesTotal }} B · RX {{ rig.state.rxBytesTotal }} B</small>
            </div>
            <button class="ghost-btn compact-ghost" @click="rig.clearSerialLog()">{{ zh ? "清空" : "Clear" }}</button>
          </div>
          <div class="rig-console-box">
            <div v-if="!rig.state.serialLogs.length" class="rig-console-empty">
              {{ zh ? "暂无串口透传数据" : "No serial data yet" }}
            </div>
            <div
              v-for="(entry, idx) in rig.state.serialLogs.slice(-60)"
              :key="idx"
              class="rig-log-line"
              :data-dir="entry.direction"
            >
              <span>{{ fmtLogTime(entry.timestampMs) }}</span>
              <strong>[{{ entry.direction }}]</strong>
              <code>{{ entry.text }}</code>
            </div>
          </div>
          <div class="rig-raw-row">
            <input
              v-model="rawInput"
              type="text"
              :placeholder="rig.state.protocol === 'ICOM_CIV' ? (zh ? '输入 HEX，如 03 或 FE FE 5E E0 03 FD' : 'HEX e.g. 03 or FE FE 5E E0 03 FD') : (zh ? '输入 CAT 命令，如 FA;' : 'CAT e.g. FA;')"
              @keydown.enter.prevent="sendRaw"
            />
            <button class="primary-btn compact" @click="sendRaw">{{ zh ? "发送" : "Send" }}</button>
          </div>
        </article>
      </div>
    </div>

    <!-- 底部 NRL 语音混合 PTT 控制栏 -->
    <footer class="card rig-ptt-bar">
      <button
        type="button"
        class="rig-ptt-btn"
        :class="{ 'is-tx': visualTx }"
        @pointerdown.prevent="onPttPointerDown"
        @pointerup.prevent="onPttPointerUp"
        @pointercancel="onPttPointerCancel"
        @contextmenu.prevent
      >
        {{ visualTx ? (zh ? "正在发射 · 轻按结束" : "Transmitting · Tap to Stop") : (zh ? "按住发射 / 轻按锁定" : "Hold to TX / Tap to Lock") }}
      </button>
    </footer>
    </template>

    <!-- 皮肤选择弹窗 -->
    <div v-if="showSkinModal" class="rig-modal-mask" @click.self="showSkinModal = false">
      <div class="card rig-modal">
        <div class="rig-card-head">
          <strong>{{ zh ? "选择电台面板皮肤" : "Select Rig Panel Skin" }}</strong>
          <button class="ghost-btn compact-ghost" @click="showSkinModal = false">×</button>
        </div>
        <div class="rig-profile-list">
          <button
            class="rig-profile-item"
            :class="{ active: rig.config.uiSkin === 'REALISTIC_PANEL' }"
            @click="chooseSkin('REALISTIC_PANEL')"
          >
            <div>
              <strong>{{ zh ? "仿真仪表" : "Realistic Panel" }}</strong>
              <small>{{ zh ? "拟真电台前面板 · 指针S表 · 物理VFO旋钮" : "Realistic faceplate · Analog needle meter · VFO dial" }}</small>
            </div>
          </button>
          <button
            class="rig-profile-item"
            :class="{ active: rig.config.uiSkin === 'MODERN_CARD' }"
            @click="chooseSkin('MODERN_CARD')"
          >
            <div>
              <strong>{{ zh ? "现代卡片" : "Modern Cards" }}</strong>
              <small>{{ zh ? "简洁信息卡片 · 高密度参数一览" : "Clean compact cards · High-density layout" }}</small>
            </div>
          </button>
        </div>
      </div>
    </div>

    <!-- 直输频率弹窗 -->
    <div v-if="showKeypadModal" class="rig-modal-mask" @click.self="showKeypadModal = false">
      <div class="card rig-modal">
        <div class="rig-card-head">
          <strong>{{ zh ? "输入频率 (Hz)" : "Enter Frequency (Hz)" }}</strong>
          <button class="ghost-btn compact-ghost" @click="showKeypadModal = false">×</button>
        </div>
        <input v-model="keypadInput" type="text" inputmode="numeric" class="rig-modal-input" @keydown.enter.prevent="confirmKeypad" />
        <small class="rig-bytes">
          {{ (rig.state.frequencyMinHz / 1000).toFixed(0) }} kHz – {{ (rig.state.frequencyMaxHz / 1_000_000).toFixed(3) }} MHz
        </small>
        <div class="rig-modal-actions">
          <button class="ghost-btn compact-ghost" @click="showKeypadModal = false">{{ zh ? "取消" : "Cancel" }}</button>
          <button class="primary-btn compact" @click="confirmKeypad">{{ zh ? "确定" : "OK" }}</button>
        </div>
      </div>
    </div>

    <!-- 频率收藏弹窗 -->
    <div v-if="showFavoritesModal" class="rig-modal-mask" @click.self="showFavoritesModal = false">
      <div class="card rig-modal">
        <div class="rig-card-head">
          <strong>{{ zh ? "常用频率收藏" : "Frequency Favorites" }}</strong>
          <button class="primary-btn compact" @click="rig.addCurrentFavorite()">
            + {{ (rig.state.frequencyHz / 1e6).toFixed(3) }}
          </button>
        </div>
        <div class="rig-fav-list">
          <div v-for="fav in rig.favorites" :key="fav.id" class="rig-fav-item" @click="rig.selectFavorite(fav); showFavoritesModal = false">
            <div>
              <strong>{{ fav.label }}</strong>
              <small>{{ (fav.frequencyHz / 1e6).toFixed(6) }} MHz · {{ fav.mode }}</small>
            </div>
            <button class="ghost-btn compact-ghost" @click.stop="rig.deleteFavorite(fav.id)">×</button>
          </div>
        </div>
      </div>
    </div>

    <!-- 电台设置弹窗 -->
    <div v-if="showConfigModal" class="rig-modal-mask" @click.self="showConfigModal = false">
      <div class="card rig-modal rig-modal-wide">
        <div class="rig-card-head">
          <strong>{{ zh ? "电台设置" : "Rig Settings" }}</strong>
          <button class="ghost-btn compact-ghost" @click="showConfigModal = false">×</button>
        </div>
        <div class="rig-model-picker">
          <span class="rig-sublabel">{{ zh ? "电台型号" : "Rig Model" }}</span>
          <button
            type="button"
            class="rig-dropdown-trigger"
            :class="{ expanded: modelDropdownExpanded }"
            @click="modelDropdownExpanded = !modelDropdownExpanded"
          >
            <div class="rig-dropdown-info">
              <strong>{{ activeProfile.brandName }} {{ activeProfile.modelName }}</strong>
              <small>{{ activeProfile.subtitle }}</small>
            </div>
            <div class="rig-dropdown-meta">
              <span v-if="activeProfile.protocol === 'ICOM_CIV'" class="rig-addr-pill">
                0x{{ formatHexByte(activeProfile.defaultCivAddress) }}
              </span>
              <span class="rig-dropdown-chevron">{{ modelDropdownExpanded ? "▴" : "▾" }}</span>
            </div>
          </button>
          <div v-if="modelDropdownExpanded" class="rig-dropdown-menu">
            <button
              v-for="p in RIG_PROFILES"
              :key="p.id"
              type="button"
              class="rig-profile-item"
              :class="{ active: p.id === rig.config.selectedProfileId }"
              @click="rig.selectProfile(p.id); modelDropdownExpanded = false"
            >
              <div>
                <strong>{{ p.brandName }} {{ p.modelName }}</strong>
                <small>{{ p.subtitle }}</small>
              </div>
              <div class="rig-dropdown-meta">
                <span v-if="p.protocol === 'ICOM_CIV'" class="rig-addr-pill">0x{{ formatHexByte(p.defaultCivAddress) }}</span>
                <span v-if="p.id === rig.config.selectedProfileId" class="rig-check-mark">✓</span>
              </div>
            </button>
          </div>
        </div>

        <template v-if="activeProfile.protocol === 'ICOM_CIV'">
          <div class="rig-config-grid">
            <label>
              <span>{{ zh ? "电台 CI-V 地址 (HEX)" : "Rig CI-V Addr (HEX)" }}</span>
              <input v-model="draftCivHex" maxlength="2" />
            </label>
            <label>
              <span>{{ zh ? "控制器地址 (HEX)" : "Controller Addr (HEX)" }}</span>
              <input v-model="draftCtrlHex" maxlength="2" />
            </label>
          </div>
          <div class="rig-chips">
            <span class="rig-inline-label">{{ zh ? "波特率" : "Baud" }}</span>
            <button v-for="b in [4800, 9600, 19200]" :key="b" class="rig-chip" :class="{ active: draftBaud === b }" @click="draftBaud = b">{{ b }}</button>
          </div>
          <div class="rig-chips">
            <span class="rig-inline-label">{{ zh ? "轮询" : "Poll" }}</span>
            <button
              v-for="opt in [{ ms: 500, l: '500ms' }, { ms: 1000, l: '1s' }, { ms: 2000, l: '2s' }, { ms: 0, l: zh ? '关闭' : 'Off' }]"
              :key="opt.ms"
              class="rig-chip"
              :class="{ active: draftPollMs === opt.ms }"
              @click="draftPollMs = opt.ms"
            >{{ opt.l }}</button>
          </div>
          <div v-if="activeProfile.capabilities.supportsSoftPtt" class="rig-chips">
            <span class="rig-inline-label">PTT</span>
            <button class="rig-chip" :class="{ active: draftPttPolicy === 'HARDWARE_ONLY' }" @click="draftPttPolicy = 'HARDWARE_ONLY'">
              {{ zh ? "仅 NRL 硬件 PTT" : "HW PTT Only" }}
            </button>
            <button class="rig-chip" :class="{ active: draftPttPolicy === 'CIV_AND_NRL' }" @click="draftPttPolicy = 'CIV_AND_NRL'">
              {{ zh ? "NRL + CI-V 软 PTT" : "NRL + CI-V PTT" }}
            </button>
          </div>
          <p v-else class="rig-note">
            {{ zh ? `${activeProfile.modelName} 硬件无 CI-V 软 PTT 指令 (1C 00)，自动使用 NRL 盒子硬件 PTT。` : `${activeProfile.modelName} has no CI-V soft PTT (1C 00); uses NRL hardware PTT.` }}
          </p>
          <label class="rig-check">
            <input v-model="draftFilterEcho" type="checkbox" />
            <span>{{ zh ? "过滤单线 CI-V 回显" : "Filter single-wire CI-V echo" }}</span>
          </label>
          <label class="rig-check">
            <input v-model="draftDemoMode" type="checkbox" />
            <span>{{ zh ? "离线演示模式（模拟信号与表头响应）" : "Offline Demo Mode (simulate meters)" }}</span>
          </label>
          <button class="primary-btn" style="width: 100%" @click="saveRigConfig">
            {{ zh ? "保存并重新连接 CI-V" : "Save & Reconnect CI-V" }}
          </button>
        </template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.rig-shell {
  display: flex;
  flex-direction: column;
  gap: var(--gap-md);
}

.rig-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
  border-radius: 14px;
  background: rgba(255, 145, 87, 0.14);
  border: 1px solid rgba(255, 145, 87, 0.45);
}
.rig-banner.demo {
  background: rgba(56, 189, 248, 0.14);
  border-color: rgba(56, 189, 248, 0.45);
}
.rig-banner.demo .rig-banner-text strong { color: #38bdf8; }

.rig-banner-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12px;
}

.rig-banner-text strong { color: #ffd36a; font-size: 13px; }
.rig-banner-text span { color: var(--text-dim); }
.rig-banner-actions { display: flex; gap: 6px; flex-wrap: wrap; }

.rig-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 16px;
}

.rig-title-group {
  display: flex;
  align-items: center;
  gap: 12px;
}

.rig-brand-badge {
  width: 38px;
  height: 38px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 700;
  font-size: 12px;
}

.rig-title-row { display: flex; align-items: center; gap: 8px; font-size: 15px; }
.rig-addr-pill {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 6px;
  background: rgba(91, 192, 255, 0.15);
  color: var(--cool);
}

.rig-status-row {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-dim);
  font-size: 12px;
  margin-top: 2px;
}

.rig-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.35);
  flex-shrink: 0;
}
.rig-dot[data-state="CONNECTED"], .rig-dot[data-state="RX"] { background: var(--success); }
.rig-dot[data-state="CONNECTING"] { background: var(--warn); }
.rig-dot[data-state="ERROR"], .rig-dot[data-state="TX"] { background: #ff453a; }

.rig-txrx-pill, .rig-demo-pill {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 10px;
  font-weight: 800;
  padding: 0 5px;
  border-radius: 4px;
  line-height: 1.5;
  background: rgba(255, 255, 255, 0.08);
  color: var(--text-dim);
}
.rig-txrx-pill.tx { background: rgba(255, 69, 58, 0.22); color: #ff6b6b; }
.rig-txrx-pill.rx { background: rgba(92, 230, 169, 0.2); color: var(--success); }
.rig-demo-pill { background: rgba(56, 189, 248, 0.18); color: #38bdf8; }
.rig-status-text.tx { color: #ff7b7b; font-weight: 600; }
.rig-status-text.rx { color: var(--success); font-weight: 600; }

.rig-header-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }

.rig-error {
  padding: 8px 12px;
  border-radius: 10px;
  background: rgba(255, 86, 86, 0.16);
  color: #ff9a9a;
  font-size: 12px;
}

.rig-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  gap: var(--gap-md);
}

@media (max-width: 960px) {
  .rig-grid { grid-template-columns: 1fr; }
}

.rig-col { display: flex; flex-direction: column; gap: var(--gap-md); min-width: 0; }
.rig-card { padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
.rig-card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.rig-sublabel { font-size: 11px; color: var(--text-dim); text-transform: uppercase; letter-spacing: 0.04em; font-weight: 600; }
.rig-bytes { font-size: 11px; color: var(--text-dim); margin-left: 8px; font-family: ui-monospace, monospace; }

.rig-vfo-head { display: flex; align-items: center; justify-content: space-between; }
.rig-vfo-tags { display: flex; align-items: center; gap: 6px; }
.rig-pill {
  font-size: 11px;
  font-weight: 700;
  padding: 2px 8px;
  border-radius: 6px;
}
.rig-pill.blue { background: rgba(91, 192, 255, 0.18); color: var(--cool); }
.rig-pill.amber { background: rgba(255, 194, 0, 0.16); color: #ffc200; }
.rig-pill.red { background: rgba(255, 82, 82, 0.25); color: #ff8a8a; }

.rig-freq-screen {
  background: #070b0e;
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: 12px;
  padding: 12px 14px;
  display: flex;
  align-items: center;
  justify-content: center;
  user-select: none;
}

.rig-divider {
  height: 1px;
  background: rgba(255, 255, 255, 0.08);
  margin: 1px 0;
}

.freq-seg {
  font-size: clamp(30px, 4vw, 44px);
  font-weight: 700;
  color: #ffc200;
  cursor: pointer;
}
.freq-seg.hz { font-size: clamp(24px, 3vw, 34px); }
.freq-seg.active { color: #ffffff; text-shadow: 0 0 12px rgba(91, 192, 255, 0.45); }
.freq-unit { margin-left: 8px; font-size: 12px; color: var(--text-dim); }

.rig-step-row { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
.rig-step-group {
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid var(--panel-border);
  overflow: hidden;
}
.rig-step-group.active { border-color: rgba(91, 192, 255, 0.6); background: rgba(91, 192, 255, 0.12); }
.rig-step-group button {
  background: transparent;
  border: none;
  color: #fff;
  padding: 6px 12px;
  cursor: pointer;
  font-size: 16px;
  font-weight: 700;
}
.rig-step-group span { font-size: 11px; color: var(--text-dim); cursor: pointer; }

.rig-vfob-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.rig-vfob-text { font-family: ui-monospace, monospace; font-size: 12px; color: var(--text-dim); }
.rig-mini-actions { display: flex; gap: 6px; flex-wrap: wrap; }

.rig-meter-row { display: flex; align-items: center; gap: 10px; }
.rig-tx-meters { display: grid; grid-template-columns: repeat(auto-fit, minmax(100px, 1fr)); gap: 10px; }
.rig-meter { flex: 1; display: flex; flex-direction: column; gap: 4px; }
.rig-meter-head { display: flex; justify-content: space-between; font-size: 11px; color: var(--text-dim); }
.rig-meter-head strong { font-family: ui-monospace, monospace; }
.rig-meter-head .ok { color: var(--success); }
.rig-meter-head .amber { color: var(--warn); }
.rig-meter-head .cool { color: var(--cool); }
.rig-meter-head .danger { color: #ff7b7b; }
.rig-meter-track { height: 7px; border-radius: 999px; background: rgba(255, 255, 255, 0.08); overflow: hidden; }
.rig-meter-fill { height: 100%; border-radius: 999px; transition: width 100ms linear; }
.rig-meter-fill.ok { background: var(--success); }
.rig-meter-fill.amber { background: var(--warn); }
.rig-meter-fill.cool { background: var(--cool); }
.rig-meter-fill.danger { background: #ff6b6b; }

.rig-sql-badge {
  font-size: 11px;
  font-weight: 600;
  padding: 4px 8px;
  border-radius: 8px;
  background: rgba(255, 255, 255, 0.06);
  color: var(--text-dim);
  white-space: nowrap;
}
.rig-sql-badge.open { background: rgba(92, 230, 169, 0.16); color: var(--success); }

.rig-chips { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
.rig-inline-label { font-size: 12px; color: var(--text-dim); margin-right: 4px; }
.rig-chip {
  border: 1px solid var(--panel-border);
  background: rgba(255, 255, 255, 0.05);
  color: #f7f2e8;
  border-radius: 8px;
  padding: 5px 10px;
  font-size: 12px;
  cursor: pointer;
}
.rig-chip.active {
  background: rgba(91, 192, 255, 0.2);
  border-color: rgba(91, 192, 255, 0.65);
  color: var(--cool);
  font-weight: 600;
}
.rig-chip.amber.active { background: rgba(255, 194, 0, 0.2); border-color: rgba(255, 194, 0, 0.65); color: #ffc200; }
.rig-chip.ok.active { background: rgba(92, 230, 169, 0.2); border-color: rgba(92, 230, 169, 0.65); color: var(--success); }
.rig-chip.danger.active { background: rgba(255, 86, 86, 0.22); border-color: rgba(255, 86, 86, 0.65); color: #ff8a8a; }

.rig-sliders { display: flex; flex-direction: column; gap: 8px; }
.rig-slider-row {
  display: grid;
  grid-template-columns: 56px 1fr 78px;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
.rig-slider-row strong {
  text-align: right;
  font-family: ui-monospace, monospace;
  font-size: 11px;
  color: var(--text-dim);
}

.rig-console-box {
  background: rgba(5, 8, 13, 0.85);
  border: 1px solid var(--panel-border);
  border-radius: 10px;
  padding: 8px 10px;
  height: 150px;
  overflow-y: auto;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.rig-console-empty { color: var(--text-dim); opacity: 0.65; }
.rig-log-line { display: flex; gap: 6px; line-height: 1.35; }
.rig-log-line[data-dir="TX"] { color: #ffc200; }
.rig-log-line[data-dir="RX"] { color: #5ce6a9; }
.rig-log-line[data-dir="SYS"] { color: #93c5fd; }
.rig-raw-row { display: flex; gap: 8px; }
.rig-raw-row input, .rig-modal-input, .rig-config-grid input {
  flex: 1;
  background: rgba(0, 0, 0, 0.35);
  border: 1px solid var(--panel-border);
  border-radius: 8px;
  color: #f7f2e8;
  padding: 7px 10px;
  font-family: ui-monospace, monospace;
  font-size: 12px;
}

.rig-ptt-bar {
  display: flex;
  align-items: center;
  padding: 10px 14px;
}
.rig-ptt-btn {
  width: 100%;
  height: 46px;
  border-radius: 12px;
  border: none;
  background: linear-gradient(135deg, #2b7fff, #5bc0ff);
  color: #fff;
  font-weight: 700;
  font-size: 14px;
  cursor: pointer;
  user-select: none;
  touch-action: none;
  transition: transform 90ms ease, box-shadow 90ms ease;
}
.rig-ptt-btn.is-tx {
  background: linear-gradient(135deg, #e03e3e, #ff6b6b);
  transform: scale(0.985);
  box-shadow: 0 0 18px rgba(255, 69, 58, 0.35);
}

.rig-modal-mask {
  position: fixed;
  inset: 0;
  z-index: 60;
  background: rgba(0, 0, 0, 0.6);
  display: grid;
  place-items: center;
  padding: 20px;
}
.rig-modal {
  width: min(440px, 100%);
  max-height: 85vh;
  overflow-y: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  background: #0d1724;
  border: 1px solid rgba(255, 255, 255, 0.14);
}
.rig-modal-wide { width: min(560px, 100%); }
.rig-modal-actions { display: flex; justify-content: flex-end; gap: 8px; }
.rig-model-picker { display: flex; flex-direction: column; gap: 6px; }
.rig-dropdown-trigger {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  text-align: left;
  padding: 10px 12px;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid var(--panel-border);
  color: #f7f2e8;
  cursor: pointer;
}
.rig-dropdown-trigger.expanded { border-color: var(--cool); background: rgba(91, 192, 255, 0.1); }
.rig-dropdown-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.rig-dropdown-info small { color: var(--text-dim); font-size: 11px; }
.rig-dropdown-meta { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
.rig-dropdown-chevron { color: var(--text-dim); font-size: 13px; }
.rig-dropdown-menu {
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 220px;
  overflow-y: auto;
  padding: 6px;
  border-radius: 10px;
  background: rgba(5, 10, 18, 0.72);
  border: 1px solid rgba(255, 255, 255, 0.1);
}
.rig-check-mark { color: var(--cool); font-weight: 800; font-size: 14px; }
.rig-profile-list, .rig-fav-list { display: flex; flex-direction: column; gap: 6px; max-height: 240px; overflow-y: auto; }
.rig-profile-item, .rig-fav-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  text-align: left;
  padding: 9px 12px;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid var(--panel-border);
  color: #f7f2e8;
  cursor: pointer;
}
.rig-profile-item.active { border-color: var(--cool); background: rgba(91, 192, 255, 0.14); }
.rig-profile-item div, .rig-fav-item div { display: flex; flex-direction: column; gap: 2px; }
.rig-profile-item small, .rig-fav-item small { color: var(--text-dim); font-size: 11px; }
.rig-config-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.rig-config-grid label { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-dim); }
.rig-note { margin: 0; font-size: 11px; color: var(--warn); }
.rig-check { display: flex; align-items: center; gap: 8px; font-size: 12px; }
</style>
