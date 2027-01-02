<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRigStore } from "@/stores/rig";
import DotMatrixFrequency from "@/components/DotMatrixFrequency.vue";
import { tuneFrequency } from "@/lib/rig/civCodec";
import {
  formatHexByte,
  RigMeterMath,
  type RigBandPreset,
  type RigMeterKind,
  type RigOption,
  type RigSliderKind,
  type RigToggleKind,
} from "@/lib/rig/models";

const props = defineProps<{
  language: "zh" | "en";
  currentGroupId: number;
  currentGroupName: string;
  nrlConnected: boolean;
  isTransmitting: boolean;
  activeSpeaker: string;
  needsPrivateRoom: boolean;
  showSerialConsole: boolean;
  rawInput: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "switch-group", groupId: number): void;
  (e: "open-config"): void;
  (e: "open-skin"): void;
  (e: "open-favorites"): void;
  (e: "open-keypad"): void;
  (e: "toggle-console"): void;
  (e: "update:rawInput", value: string): void;
  (e: "send-raw"): void;
  (e: "ptt-down"): void;
  (e: "ptt-up"): void;
}>();

const rig = useRigStore();
const zh = computed(() => props.language === "zh");

const VFO_STEPS = [
  { label: "10Hz", segment: "Hz" as const, mult: 10 },
  { label: "100Hz", segment: "Hz" as const, mult: 100 },
  { label: "1kHz", segment: "kHz" as const, mult: 1 },
  { label: "10kHz", segment: "kHz" as const, mult: 10 },
  { label: "100kHz", segment: "kHz" as const, mult: 100 },
  { label: "1MHz", segment: "MHz" as const, mult: 1 },
];

const VFO_THROTTLE_MS = 200;

const stepIndex = ref(2);
const dialLocked = ref(false);
const tuningSegment = ref<"MHz" | "kHz" | "Hz">("kHz");
const dialAngleDeg = ref(0);
const dialCanvas = ref<HTMLCanvasElement | null>(null);
const dialPreviewHz = ref<number | null>(null);
const displayedFrequencyHz = computed(() => dialPreviewHz.value ?? rig.state.frequencyHz);

let vfoDragging = false;
let vfoPrevAngle = 0;
let vfoAccumDeg = 0;
let lastSentHz = 0;
let lastSentAtMs = 0;
let wheelFlushTimer: ReturnType<typeof setTimeout> | null = null;
let activePot: { kind: RigSliderKind; startY: number; basePct: number } | null = null;

const RIG_PTT_HOLD_THRESHOLD_MS = 400;
let pttDownAtMs = 0;
let pttStartedFromIdle = false;
let pttPointerId: number | null = null;

const currentStep = computed(() => VFO_STEPS[Math.max(0, Math.min(VFO_STEPS.length - 1, stepIndex.value))]);
const isTx = computed(() => props.isTransmitting);

function onPttPointerDown(event: PointerEvent) {
  if (event.button !== 0 && event.pointerType === "mouse") return;
  if (isTx.value) {
    pttStartedFromIdle = false;
    pttPointerId = null;
    emit("ptt-up");
    return;
  }
  pttStartedFromIdle = true;
  pttDownAtMs = performance.now();
  pttPointerId = event.pointerId;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  emit("ptt-down");
}

function onPttPointerUp(event: PointerEvent) {
  if (!pttStartedFromIdle || (pttPointerId !== null && event.pointerId !== pttPointerId)) return;
  const elapsed = performance.now() - pttDownAtMs;
  pttStartedFromIdle = false;
  pttPointerId = null;
  if (elapsed >= RIG_PTT_HOLD_THRESHOLD_MS) {
    emit("ptt-up");
  }
}

function onPttPointerCancel(event: PointerEvent) {
  if (!pttStartedFromIdle || (pttPointerId !== null && event.pointerId !== pttPointerId)) return;
  pttStartedFromIdle = false;
  pttPointerId = null;
  emit("ptt-up");
}

const sProgress = computed(() => {
  if (rig.state.protocol === "YAESU_JSON_GATEWAY") {
    return Math.max(0, Math.min(1, rig.state.sMeterRaw / 15));
  }
  return Math.max(0, Math.min(1, rig.state.sMeterRaw / 241));
});

const txMeters = computed<RigMeterKind[]>(() =>
  rig.state.capabilities.meters.filter((m) => m !== "S_METER" && m !== "COMP").slice(0, 3),
);

const primaryStatusText = computed(() => {
  if (isTx.value && txMeters.value.includes("POWER")) {
    return `PO ${Math.round((rig.state.powerPct * rig.state.maxPowerWatts) / 100)}W`;
  }
  return rig.state.sMeterLabel;
});

const visibleToggles = computed(() =>
  rig.state.capabilities.toggles.filter((t) => t !== "DATA" && t !== "SPLIT"),
);

const shortPttTag = computed(() => {
  if (rig.config.demoMode) return zh.value ? "模拟PTT" : "Demo PTT";
  if (rig.state.protocol === "YAESU_JSON_GATEWAY") return zh.value ? "网关PTT" : "GW PTT";
  if (rig.state.capabilities.supportsSoftPtt && rig.config.pttPolicy === "CIV_AND_NRL") {
    return zh.value ? "CI-V软PTT" : "CI-V PTT";
  }
  return zh.value ? "硬件PTT" : "HW PTT";
});

const headerStatusText = computed(() => {
  if (isTx.value) return zh.value ? `发射中 · ${shortPttTag.value}` : `TX · ${shortPttTag.value}`;
  if (props.activeSpeaker) return zh.value ? `来话 ${props.activeSpeaker}` : `RX ${props.activeSpeaker}`;
  return shortPttTag.value;
});

const linkLedColor = computed(() => {
  switch (rig.state.connection) {
    case "CONNECTED": return "#32e67a";
    case "CONNECTING": return "#ffbc1a";
    case "ERROR": return "#ff453a";
    default: return "#475060";
  }
});

function dotColor(index: number, count: number, kind: "S" | "PWR" | "SWR" | "ALC" | "CYAN"): string {
  const f = (index + 1) / count;
  if (kind === "S") return f > 0.78 ? "#ff453a" : f > 0.55 ? "#ffbc1a" : "#32e67a";
  if (kind === "PWR") return f > 0.80 ? "#ff453a" : f > 0.50 ? "#ffbc1a" : "#32e67a";
  if (kind === "SWR") return f > 0.50 ? "#ff453a" : f > 0.33 ? "#ffbc1a" : "#38bdf8";
  if (kind === "ALC") return f > 0.80 ? "#ff453a" : f > 0.60 ? "#ffbc1a" : "#c084fc";
  return "#38bdf8";
}

function isDotLit(index: number, count: number, progress: number): boolean {
  const lit = Math.round(Math.max(0, Math.min(1, progress)) * count);
  return index < lit;
}

function meterInfo(kind: RigMeterKind) {
  switch (kind) {
    case "POWER":
      return {
        label: "PWR",
        valueText: `${Math.round((rig.state.powerPct * rig.state.maxPowerWatts) / 100)}W`,
        valueColor: "#ffbc1a",
        progress: Math.max(0, Math.min(1, rig.state.powerPct / 100)),
        palette: "PWR" as const,
      };
    case "SWR": {
      const swr = RigMeterMath.normalizeSwr(rig.state.swr);
      return {
        label: "SWR",
        valueText: RigMeterMath.formatSwr(swr),
        valueColor: !Number.isFinite(swr) || swr >= 3.0 ? "#ff453a" : swr >= 2.0 ? "#ffbc1a" : "#38bdf8",
        progress: RigMeterMath.swrProgress(swr),
        palette: "SWR" as const,
      };
    }
    case "ALC":
      return {
        label: "ALC",
        valueText: `${rig.state.alcPct}%`,
        valueColor: "#c084fc",
        progress: Math.max(0, Math.min(1, rig.state.alcPct / 100)),
        palette: "ALC" as const,
      };
    case "VD":
      return {
        label: "VD",
        valueText: `${((rig.state.vdRaw / 241) * 16).toFixed(1)}V`,
        valueColor: "#38bdf8",
        progress: Math.max(0, Math.min(1, rig.state.vdRaw / 241)),
        palette: "CYAN" as const,
      };
    case "ID":
    default:
      return {
        label: "ID",
        valueText: `${((rig.state.idRaw / 241) * 25).toFixed(1)}A`,
        valueColor: "#38bdf8",
        progress: Math.max(0, Math.min(1, rig.state.idRaw / 241)),
        palette: "CYAN" as const,
      };
  }
}

function selectSegment(seg: "MHz" | "kHz" | "Hz") {
  tuningSegment.value = seg;
  stepIndex.value = seg === "MHz" ? 5 : seg === "kHz" ? 2 : 1;
}

function selectStep(idx: number) {
  stepIndex.value = idx;
  tuningSegment.value = VFO_STEPS[idx].segment;
}

function clearWheelFlushTimer() {
  if (wheelFlushTimer !== null) {
    clearTimeout(wheelFlushTimer);
    wheelFlushTimer = null;
  }
}

function flushPreviewFrequency() {
  clearWheelFlushTimer();
  const finalHz = dialPreviewHz.value;
  if (finalHz !== null && finalHz !== lastSentHz) {
    rig.dispatchCommand("frequency", String(finalHz));
    lastSentHz = finalHz;
    lastSentAtMs = performance.now();
  }
  dialPreviewHz.value = null;
}

function applyThrottledStep(
  segment: "MHz" | "kHz" | "Hz",
  totalSteps: number,
  scheduleTrailingFlush: boolean,
) {
  if (totalSteps === 0) return;
  const base = dialPreviewHz.value ?? rig.state.frequencyHz;
  if (dialPreviewHz.value === null) {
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
  dialPreviewHz.value = nextHz;
  const now = performance.now();
  if (now - lastSentAtMs >= VFO_THROTTLE_MS && nextHz !== lastSentHz) {
    rig.dispatchCommand("frequency", String(nextHz));
    lastSentHz = nextHz;
    lastSentAtMs = now;
  }
  if (scheduleTrailingFlush) {
    clearWheelFlushTimer();
    wheelFlushTimer = setTimeout(() => {
      flushPreviewFrequency();
    }, VFO_THROTTLE_MS);
  }
}

function stepDelta(detents: number) {
  if (dialLocked.value || detents === 0) return;
  const s = currentStep.value;
  const base = dialPreviewHz.value ?? rig.state.frequencyHz;
  clearWheelFlushTimer();
  dialPreviewHz.value = null;
  const nextHz = tuneFrequency(
    base,
    s.segment,
    detents * s.mult,
    rig.state.frequencyMinHz,
    rig.state.frequencyMaxHz,
  );
  rig.dispatchCommand("frequency", String(nextHz));
  lastSentHz = nextHz;
  lastSentAtMs = performance.now();
}

function handleWheelTune(deltaSteps: number) {
  applyThrottledStep(tuningSegment.value, deltaSteps, true);
}

function handleDialWheel(event: WheelEvent) {
  event.preventDefault();
  if (dialLocked.value) return;
  const dir = event.deltaY < 0 ? 1 : -1;
  dialAngleDeg.value += dir * 15;
  applyThrottledStep(currentStep.value.segment, dir * currentStep.value.mult, true);
}

function onDialPointerDown(event: PointerEvent) {
  const el = dialCanvas.value;
  if (!el || dialLocked.value) return;
  clearWheelFlushTimer();
  el.setPointerCapture(event.pointerId);
  const rect = el.getBoundingClientRect();
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const base = dialPreviewHz.value ?? rig.state.frequencyHz;
  dialPreviewHz.value = base;
  lastSentHz = base;
  lastSentAtMs = performance.now();
  vfoDragging = true;
  vfoPrevAngle = Math.atan2(event.clientY - cy, event.clientX - cx);
  vfoAccumDeg = 0;
}

function onDialPointerMove(event: PointerEvent) {
  const el = dialCanvas.value;
  if (!vfoDragging || !el || dialLocked.value) return;
  const rect = el.getBoundingClientRect();
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const angle = Math.atan2(event.clientY - cy, event.clientX - cx);
  let delta = angle - vfoPrevAngle;
  if (delta > Math.PI) delta -= Math.PI * 2;
  if (delta < -Math.PI) delta += Math.PI * 2;
  const deg = (delta * 180) / Math.PI;
  vfoPrevAngle = angle;
  dialAngleDeg.value += deg;
  vfoAccumDeg += deg;
  if (Math.abs(vfoAccumDeg) >= 15) {
    const steps = Math.trunc(vfoAccumDeg / 15);
    vfoAccumDeg -= steps * 15;
    applyThrottledStep(currentStep.value.segment, steps * currentStep.value.mult, false);
  }
}

function onDialPointerUp() {
  if (!vfoDragging) return;
  vfoDragging = false;
  flushPreviewFrequency();
}

function sliderLabel(kind: RigSliderKind): string {
  if (zh.value) {
    return { RF_POWER: "功率", AF_GAIN: "音量", RF_GAIN: "RF增益", SQL: "静噪", MIC_GAIN: "话筒", NR_LEVEL: "NR强度" }[kind];
  }
  return { RF_POWER: "PWR", AF_GAIN: "AF", RF_GAIN: "RF", SQL: "SQL", MIC_GAIN: "MIC", NR_LEVEL: "NR" }[kind];
}

function sliderAccent(kind: RigSliderKind): string {
  return {
    RF_POWER: "#ffbc1a",
    AF_GAIN: "#32e67a",
    RF_GAIN: "#38bdf8",
    SQL: "#60a5fa",
    MIC_GAIN: "#ff453a",
    NR_LEVEL: "#c084fc",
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

function sliderReadout(kind: RigSliderKind): string {
  const v = sliderValue(kind);
  return kind === "RF_POWER" ? `${v}%·${Math.round((v * rig.state.maxPowerWatts) / 100)}W` : `${v}%`;
}

function potArcPath(percent: number): string {
  const cx = 32;
  const cy = 32;
  const r = 26;
  const startDeg = 135;
  const sweepDeg = (Math.max(0, Math.min(100, percent)) / 100) * 270;
  if (sweepDeg <= 0.5) return "";
  const endDeg = startDeg + sweepDeg;
  const toRad = (d: number) => (d * Math.PI) / 180;
  const x1 = cx + r * Math.cos(toRad(startDeg));
  const y1 = cy + r * Math.sin(toRad(startDeg));
  const x2 = cx + r * Math.cos(toRad(endDeg));
  const y2 = cy + r * Math.sin(toRad(endDeg));
  const large = sweepDeg > 180 ? 1 : 0;
  return `M ${x1.toFixed(2)} ${y1.toFixed(2)} A ${r} ${r} 0 ${large} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
}

function onPotPointerDown(kind: RigSliderKind, event: PointerEvent) {
  activePot = { kind, startY: event.clientY, basePct: sliderValue(kind) };
  window.addEventListener("pointermove", onPotPointerMove);
  window.addEventListener("pointerup", onPotPointerUp);
}

function onPotPointerMove(event: PointerEvent) {
  if (!activePot) return;
  const dy = activePot.startY - event.clientY;
  const nextPct = Math.max(0, Math.min(100, Math.round(activePot.basePct + dy * 0.7)));
  if (nextPct !== sliderValue(activePot.kind)) {
    rig.dispatchCommand("slider", activePot.kind, String(nextPct));
  }
}

function onPotPointerUp() {
  activePot = null;
  window.removeEventListener("pointermove", onPotPointerMove);
  window.removeEventListener("pointerup", onPotPointerUp);
}

function onPotWheel(kind: RigSliderKind, event: WheelEvent) {
  event.preventDefault();
  const delta = event.deltaY < 0 ? 3 : -3;
  const nextPct = Math.max(0, Math.min(100, sliderValue(kind) + delta));
  rig.dispatchCommand("slider", kind, String(nextPct));
}

function selectBand(band: RigBandPreset) {
  rig.dispatchCommand("frequency", String(band.frequencyHz));
  if (rig.state.modes.some((m) => m.toLowerCase() === band.defaultMode.toLowerCase())) {
    rig.dispatchCommand("mode", band.defaultMode);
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
    return !cur || cur.label === "OFF" ? "PRE" : cur.label;
  }
  if (kind === "ATT") {
    const cur = caps.attOptions.find((o) => o.code === rig.state.attCode) ?? caps.attOptions[0];
    return !cur || cur.label === "OFF" ? "ATT" : cur.label;
  }
  if (kind === "AGC") {
    const cur = caps.agcOptions.find((o) => o.code === rig.state.agcCode) ?? caps.agcOptions[0];
    return `AGC ${cur?.label ?? ""}`;
  }
  if (kind === "TUNER") return rig.state.tunerOn ? "ATU ON" : "ATU";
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

function fmtLogTime(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}

function drawVfoDial() {
  const canvas = dialCanvas.value;
  if (!canvas) return;
  const dpr = window.devicePixelRatio || 1;
  const cssSize = canvas.clientWidth || 164;
  const s = Math.max(1, Math.round(cssSize * dpr));
  if (canvas.width !== s || canvas.height !== s) {
    canvas.width = s;
    canvas.height = s;
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  ctx.clearRect(0, 0, s, s);
  const c = s / 2;
  const outerR = s / 2;

  for (let i = 0; i < 60; i++) {
    const a = ((i * 6 - 90) * Math.PI) / 180;
    const major = i % 5 === 0;
    const rIn = outerR - (major ? 9 : 5) * dpr;
    const rOut = outerR - 1 * dpr;
    ctx.strokeStyle = major ? "#aab4c4" : "rgba(107,118,136,0.6)";
    ctx.lineWidth = (major ? 1.5 : 0.9) * dpr;
    ctx.beginPath();
    ctx.moveTo(c + Math.cos(a) * rIn, c + Math.sin(a) * rIn);
    ctx.lineTo(c + Math.cos(a) * rOut, c + Math.sin(a) * rOut);
    ctx.stroke();
  }

  ctx.fillStyle = dialLocked.value ? "#ffbc1a" : isTx.value ? "#ff453a" : "#38bdf8";
  ctx.beginPath();
  ctx.moveTo(c, 2 * dpr);
  ctx.lineTo(c - 4.5 * dpr, 9.5 * dpr);
  ctx.lineTo(c + 4.5 * dpr, 9.5 * dpr);
  ctx.closePath();
  ctx.fill();

  const dialR = outerR - 12 * dpr;
  ctx.fillStyle = "rgba(0,0,0,0.55)";
  ctx.beginPath();
  ctx.arc(c, c + 3 * dpr, dialR + 2 * dpr, 0, Math.PI * 2);
  ctx.fill();

  ctx.save();
  ctx.translate(c, c);
  ctx.rotate((dialAngleDeg.value * Math.PI) / 180);

  for (let i = 0; i < 48; i++) {
    const a = (i * 7.5 * Math.PI) / 180;
    ctx.strokeStyle = i % 2 === 0 ? "#5d6676" : "#1d222a";
    ctx.lineWidth = 2.2 * dpr;
    ctx.beginPath();
    ctx.moveTo(Math.cos(a) * (dialR - 5 * dpr), Math.sin(a) * (dialR - 5 * dpr));
    ctx.lineTo(Math.cos(a) * dialR, Math.sin(a) * dialR);
    ctx.stroke();
  }

  const metal = ctx.createConicGradient(0, 0, 0);
  metal.addColorStop(0, "#424a57");
  metal.addColorStop(0.16, "#8c96a6");
  metal.addColorStop(0.34, "#2b313b");
  metal.addColorStop(0.55, "#7b8596");
  metal.addColorStop(0.75, "#343b46");
  metal.addColorStop(0.9, "#939cae");
  metal.addColorStop(1, "#424a57");
  ctx.fillStyle = metal;
  ctx.beginPath();
  ctx.arc(0, 0, dialR - 4 * dpr, 0, Math.PI * 2);
  ctx.fill();

  const capR = dialR * 0.72;
  const cap = ctx.createRadialGradient(-6 * dpr, -6 * dpr, 2 * dpr, 0, 0, capR * 1.2);
  cap.addColorStop(0, "#2d333e");
  cap.addColorStop(1, "#15181f");
  ctx.fillStyle = cap;
  ctx.beginPath();
  ctx.arc(0, 0, capR, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = "rgba(90,99,115,0.45)";
  ctx.lineWidth = 1 * dpr;
  ctx.beginPath();
  ctx.arc(0, 0, capR, 0, Math.PI * 2);
  ctx.stroke();

  ctx.strokeStyle = "rgba(255,255,255,0.08)";
  ctx.lineWidth = 0.8 * dpr;
  ctx.beginPath();
  ctx.arc(0, 0, capR * 0.65, 0, Math.PI * 2);
  ctx.stroke();

  const dy = -capR * 0.62;
  const dimple = ctx.createRadialGradient(2 * dpr, dy + 2 * dpr, 1 * dpr, 0, dy, 14 * dpr);
  dimple.addColorStop(0, "#0a0c10");
  dimple.addColorStop(0.7, "#2e3440");
  dimple.addColorStop(1, "#4b5563");
  ctx.fillStyle = dimple;
  ctx.beginPath();
  ctx.arc(0, dy, 12 * dpr, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = dialLocked.value ? "rgba(255,188,26,0.65)" : "rgba(56,189,248,0.5)";
  ctx.lineWidth = 1.1 * dpr;
  ctx.beginPath();
  ctx.arc(0, dy, 12 * dpr, 0, Math.PI * 2);
  ctx.stroke();

  ctx.restore();
}

watch([dialAngleDeg, dialLocked, isTx], () => {
  drawVfoDial();
});

onMounted(() => {
  drawVfoDial();
});

onBeforeUnmount(() => {
  flushPreviewFrequency();
  window.removeEventListener("pointermove", onPotPointerMove);
  window.removeEventListener("pointerup", onPotPointerUp);
});
</script>

<template>
  <section class="fp-chassis">
    <!-- 非演示且不在私有房间时的提醒 -->
    <div v-if="!rig.config.demoMode && needsPrivateRoom" class="fp-banner warn">
      <div>
        <strong>{{ zh ? "串口透传 (Type=12) 仅在个人私有房间 1 / 2 / 3 内转发" : "COM passthrough (Type=12) only forwards inside private rooms 1 / 2 / 3" }}</strong>
        <span v-if="!nrlConnected">{{ zh ? "当前 NRL 未连接，可切换至「离线演示」先体验仿真仪表。" : "NRL disconnected. Try Demo Mode to preview the faceplate." }}</span>
        <span v-else>{{ zh ? `当前房间：${currentGroupName || "未选择"} (#${currentGroupId})` : `Current room: ${currentGroupName || "None"} (#${currentGroupId})` }}</span>
      </div>
      <div class="fp-banner-btns">
        <button class="fp-btn cyan" @click="rig.setDemoMode(true)">{{ zh ? "离线演示" : "Demo" }}</button>
        <button v-for="id in [1, 2, 3]" :key="id" class="fp-btn" @click="emit('switch-group', id)">{{ zh ? `私有${id}` : `P${id}` }}</button>
      </div>
    </div>

    <!-- 紧凑前面板顶部铭牌与快捷栏 -->
    <header class="fp-header">
      <div class="fp-nameplate">
        <div class="fp-brand-row">
          <span class="fp-brand">{{ rig.state.brandName.toUpperCase() }}</span>
          <strong class="fp-model">{{ rig.state.modelName }}</strong>
          <span v-if="rig.state.protocol === 'ICOM_CIV'" class="fp-addr">0x{{ formatHexByte(rig.config.civAddress) }}</span>
        </div>
        <div class="fp-leds">
          <span class="fp-led"><i :style="{ background: linkLedColor, opacity: rig.state.connection === 'DETACHED' ? 0.35 : 1 }"></i>LINK</span>
          <span class="fp-led">
            <i :style="{ background: isTx ? '#ff453a' : activeSpeaker ? '#32e67a' : '#475060', opacity: isTx || activeSpeaker ? 1 : 0.45 }"></i>
            {{ isTx ? "TX" : "RX" }}
          </span>
          <span v-if="rig.config.demoMode" class="fp-led"><i style="background: #38bdf8"></i>DEMO</span>
          <span class="fp-led-sep" :class="{ tx: isTx, rx: !isTx && !!activeSpeaker }">{{ headerStatusText }}</span>
        </div>
      </div>

      <div class="fp-tools">
        <button class="fp-btn" :class="{ active: rig.config.demoMode, cyan: rig.config.demoMode }" @click="rig.setDemoMode(!rig.config.demoMode)">
          {{ zh ? "演示" : "DEMO" }}
        </button>
        <button class="fp-btn amber" @click="emit('open-skin')">{{ zh ? "皮肤" : "SKIN" }}</button>
        <button class="fp-btn" @click="emit('open-favorites')">{{ zh ? "收藏" : "FAV" }}</button>
        <button class="fp-btn" :class="{ active: showSerialConsole }" @click="emit('toggle-console')">HEX</button>
        <button class="fp-btn green" @click="rig.dispatchCommand('sync')">{{ zh ? "同步" : "SYNC" }}</button>
        <button class="fp-btn" @click="emit('open-config')">{{ zh ? "机型/参数" : "RIG" }}</button>
        <button class="fp-btn" @click="emit('close')">{{ zh ? "返回" : "BACK" }}</button>
      </div>
    </header>

    <div v-if="rig.state.lastError" class="fp-error">{{ rig.state.lastError }}</div>

    <!-- 主面板双栏：左侧紧凑点阵 LCD + LED 表头 + VFO 飞梭甲板，右侧旋钮组 + 按键矩阵 + 调试终端 -->
    <div class="fp-body">
      <div class="fp-left">
        <div class="fp-bezel">
          <i class="fp-screw tl"></i><i class="fp-screw tr"></i><i class="fp-screw bl"></i><i class="fp-screw br"></i>

          <div class="fp-lcd">
            <!-- 顶部状态旗标 + SQL / PO/S 读数 -->
            <div class="fp-lcd-flags">
              <div class="fp-flag-group">
                <span class="fp-flag cyan">VFO {{ rig.state.activeVfo }}</span>
                <span class="fp-flag" :class="isTx ? 'red' : 'amber'">{{ rig.state.mode }}{{ rig.state.dataMode ? "-D" : "" }}</span>
                <span v-if="rig.state.capabilities.supportsFilterSelect" class="fp-flag green">FIL{{ rig.state.filterIndex }}</span>
                <span v-if="rig.state.splitOn" class="fp-flag red">SPLIT</span>
                <span v-if="rig.state.preampCode !== 0" class="fp-flag amber">PRE</span>
                <span v-if="rig.state.attCode !== 0" class="fp-flag amber">ATT</span>
                <span v-if="rig.state.nrOn" class="fp-flag green">NR</span>
                <span v-if="rig.state.nbOn" class="fp-flag green">NB</span>
                <span v-if="rig.state.tunerOn" class="fp-flag cyan">ATU</span>
              </div>
              <div class="fp-flag-group">
                <span v-if="rig.state.capabilities.supportsSqlStatus" class="fp-sql-pill" :class="{ open: rig.state.sqlOpen }">
                  {{ rig.state.sqlOpen ? "SQL" : "MUTE" }}
                </span>
                <span class="fp-po-pill" :class="{ tx: isTx }">{{ primaryStatusText }}</span>
              </div>
            </div>

            <!-- 5×7 点阵频率显示 -->
            <DotMatrixFrequency
              :frequency-hz="displayedFrequencyHz"
              :main-color="isTx ? '#ff453a' : '#ffbc1a'"
              :tuning-segment="tuningSegment"
              :right-aligned="true"
              @select-segment="selectSegment"
              @wheel-tune="handleWheelTune"
            />

            <!-- VFO B 与微按键 -->
            <div class="fp-lcd-foot">
              <span v-if="rig.state.capabilities.supportsVfoControl || rig.state.capabilities.supportsDualVfoRead" class="fp-vfob">
                B {{ (rig.state.vfoBHz / 1e6).toFixed(6) }} {{ rig.state.vfoBMode }}
              </span>
              <span v-else class="fp-vfob dim">{{ rig.state.transport }}</span>
              <div class="fp-micro-row">
                <button v-if="rig.state.capabilities.supportsVfoControl" class="fp-micro" @click="rig.dispatchCommand('vfo', 'SWAP')">A/B</button>
                <button v-if="rig.state.capabilities.supportsVfoControl" class="fp-micro" @click="rig.dispatchCommand('vfo', 'EQ')">A=B</button>
                <button
                  v-if="rig.state.capabilities.supportsSplit"
                  class="fp-micro"
                  :class="{ red: rig.state.splitOn }"
                  @click="rig.dispatchCommand('split', String(!rig.state.splitOn))"
                >SPL</button>
                <button class="fp-micro" @click="emit('open-keypad')">{{ zh ? "直输" : "KEY" }}</button>
              </div>
            </div>

            <div class="fp-lcd-divider"></div>

            <!-- 行 1：24 格方形 LED S-METER -->
            <div class="fp-led-row">
              <span class="fp-led-lbl">S-METER</span>
              <div class="fp-led-bar">
                <span
                  v-for="i in 24"
                  :key="i"
                  class="fp-led-cell"
                  :style="{ background: isDotLit(i - 1, 24, sProgress) ? dotColor(i - 1, 24, 'S') : '#171f26' }"
                ></span>
              </div>
              <strong class="fp-led-val amber">{{ rig.state.sMeterLabel }}</strong>
            </div>

            <!-- 行 2：3 列 12 格方形 LED TX 表头 -->
            <div v-if="txMeters.length" class="fp-tx-led-grid">
              <div v-for="m in txMeters" :key="m" class="fp-compact-meter">
                <div class="fp-compact-head">
                  <span>{{ meterInfo(m).label }}</span>
                  <strong :style="{ color: meterInfo(m).valueColor }">{{ meterInfo(m).valueText }}</strong>
                </div>
                <div class="fp-led-bar compact">
                  <span
                    v-for="i in 12"
                    :key="i"
                    class="fp-led-cell"
                    :style="{
                      background: isDotLit(i - 1, 12, meterInfo(m).progress)
                        ? dotColor(i - 1, 12, meterInfo(m).palette)
                        : '#171f26',
                    }"
                  ></span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- VFO 金属飞梭旋钮甲板 -->
        <div class="fp-deck">
          <div class="fp-step-strip">
            <span class="fp-deck-lbl">STEP</span>
            <button
              v-for="(s, idx) in VFO_STEPS"
              :key="s.label"
              class="fp-hw-key"
              :class="{ active: idx === stepIndex }"
              @click="selectStep(idx)"
            ><i></i>{{ s.label }}</button>
          </div>

          <div class="fp-dial-row">
            <div class="fp-side-keys">
              <button class="fp-round-btn active cyan" @click="stepIndex = (stepIndex + 1) % VFO_STEPS.length">
                <small>STEP</small><i></i><strong>{{ currentStep.label }}</strong>
              </button>
              <button class="fp-round-btn" @click="stepDelta(-1)">
                <small>FINE</small><i></i><strong>−</strong>
              </button>
            </div>

            <div class="fp-dial-wrap" @wheel="handleDialWheel">
              <canvas
                ref="dialCanvas"
                class="fp-dial-canvas"
                @pointerdown="onDialPointerDown"
                @pointermove="onDialPointerMove"
                @pointerup="onDialPointerUp"
                @pointercancel="onDialPointerUp"
              ></canvas>
              <span class="fp-dial-center" :class="{ locked: dialLocked }">{{ dialLocked ? "LOCK" : "VFO" }}</span>
            </div>

            <div class="fp-side-keys">
              <button class="fp-round-btn" :class="{ active: dialLocked, amber: dialLocked }" @click="dialLocked = !dialLocked">
                <small>DIAL</small><i></i><strong>{{ dialLocked ? "LOCK" : "FREE" }}</strong>
              </button>
              <button class="fp-round-btn" @click="stepDelta(1)">
                <small>FINE</small><i></i><strong>+</strong>
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="fp-right">
        <!-- 旋转电位器组 -->
        <div v-if="rig.state.capabilities.sliders.length" class="fp-deck">
          <div class="fp-deck-lbl">LEVEL / GAIN CONTROLS</div>
          <div class="fp-knob-grid">
            <div
              v-for="kind in rig.state.capabilities.sliders"
              :key="kind"
              class="fp-pot"
              @pointerdown.prevent="onPotPointerDown(kind, $event)"
              @wheel="onPotWheel(kind, $event)"
            >
              <span class="fp-pot-lbl">{{ sliderLabel(kind) }}</span>
              <svg viewBox="0 0 64 64" class="fp-pot-svg">
                <path :d="potArcPath(100)" fill="none" stroke="rgba(255,255,255,0.1)" stroke-width="4" stroke-linecap="round" />
                <path
                  v-if="sliderValue(kind) > 0"
                  :d="potArcPath(sliderValue(kind))"
                  fill="none"
                  :stroke="sliderAccent(kind)"
                  stroke-width="4"
                  stroke-linecap="round"
                />
                <circle cx="32" cy="32" r="20" fill="#1b2029" stroke="#454e5e" stroke-width="1.5" />
                <g :transform="`rotate(${-135 + (sliderValue(kind) / 100) * 270} 32 32)`">
                  <line x1="32" y1="32" x2="32" y2="15" :stroke="sliderAccent(kind)" stroke-width="3" stroke-linecap="round" />
                </g>
              </svg>
              <strong :style="{ color: sliderAccent(kind) }">{{ sliderReadout(kind) }}</strong>
            </div>
          </div>
        </div>

        <!-- 硬件按键矩阵 -->
        <div class="fp-deck">
          <div class="fp-deck-lbl">BAND</div>
          <div class="fp-key-wrap">
            <button
              v-for="band in rig.state.bands"
              :key="band.label"
              class="fp-hw-key"
              :class="{ active: Math.abs(rig.state.frequencyHz - band.frequencyHz) < 500_000, cyan: Math.abs(rig.state.frequencyHz - band.frequencyHz) < 500_000 }"
              @click="selectBand(band)"
            ><i></i>{{ band.label }}</button>
          </div>

          <div class="fp-deck-lbl" style="margin-top: 6px">MODE</div>
          <div class="fp-key-wrap">
            <button
              v-for="mode in rig.state.modes"
              :key="mode"
              class="fp-hw-key"
              :class="{ active: rig.state.mode.toLowerCase() === mode.toLowerCase() }"
              @click="rig.dispatchCommand('mode', mode)"
            ><i></i>{{ mode }}</button>
            <button
              v-if="rig.state.capabilities.supportsDataMode"
              class="fp-hw-key"
              :class="{ active: rig.state.dataMode, green: rig.state.dataMode }"
              @click="rig.dispatchCommand('toggle', 'DATA', rig.state.dataMode ? '0' : '1')"
            ><i></i>DATA</button>
            <template v-if="rig.state.capabilities.supportsFilterSelect">
              <button
                v-for="fil in [1, 2, 3]"
                :key="fil"
                class="fp-hw-key"
                :class="{ active: rig.state.filterIndex === fil, green: rig.state.filterIndex === fil }"
                @click="rig.dispatchCommand('mode', rig.state.mode, String(fil))"
              ><i></i>FIL{{ fil }}</button>
            </template>
          </div>

          <template v-if="visibleToggles.length || rig.state.capabilities.supportsPowerControl">
            <div class="fp-deck-head" style="margin-top: 6px">
              <span class="fp-deck-lbl">FUNCTIONS</span>
              <div v-if="rig.state.capabilities.supportsPowerControl" class="fp-power-btns">
                <button class="fp-hw-key" :class="{ active: rig.state.rigPowerOn === true, green: rig.state.rigPowerOn === true }" @click="rig.dispatchCommand('power', 'true')"><i></i>PWR ON</button>
                <button class="fp-hw-key" :class="{ active: rig.state.rigPowerOn === false, red: rig.state.rigPowerOn === false }" @click="rig.dispatchCommand('power', 'false')"><i></i>OFF</button>
              </div>
            </div>
            <div class="fp-key-wrap">
              <template v-for="toggle in visibleToggles" :key="toggle">
                <button
                  class="fp-hw-key"
                  :class="{ active: isToggleActive(toggle), green: isToggleActive(toggle) }"
                  @click="onClickToggle(toggle)"
                ><i></i>{{ toggleLabel(toggle) }}</button>
                <button
                  v-if="toggle === 'TUNER'"
                  class="fp-hw-key"
                  :class="{ active: rig.state.tuningActive, amber: rig.state.tuningActive }"
                  @click="rig.dispatchCommand('toggle', 'TUNER', '2')"
                ><i></i>{{ rig.state.tuningActive ? (zh ? "调谐中" : "TUNING") : "TUNE" }}</button>
              </template>
            </div>
          </template>
        </div>

        <!-- 串口调试终端 -->
        <div v-if="showSerialConsole" class="fp-deck">
          <div class="fp-deck-head">
            <span class="fp-deck-lbl">CI-V / CAT MONITOR · TX {{ rig.state.txBytesTotal }}B · RX {{ rig.state.rxBytesTotal }}B</span>
            <button class="fp-btn" @click="rig.clearSerialLog()">{{ zh ? "清空" : "CLEAR" }}</button>
          </div>
          <div class="fp-console-box">
            <div v-if="!rig.state.serialLogs.length" class="fp-console-empty">{{ zh ? "暂无串口透传数据" : "No serial data yet" }}</div>
            <div v-for="(entry, idx) in rig.state.serialLogs.slice(-60)" :key="idx" class="fp-log" :data-dir="entry.direction">
              <span>{{ fmtLogTime(entry.timestampMs) }}</span>
              <strong>[{{ entry.direction }}]</strong>
              <code>{{ entry.text }}</code>
            </div>
          </div>
          <div class="fp-raw-row">
            <input
              :value="rawInput"
              type="text"
              :placeholder="rig.state.protocol === 'ICOM_CIV' ? (zh ? 'HEX 如 03 或 FE FE 5E E0 03 FD' : 'HEX e.g. 03') : 'CAT e.g. FA;'"
              @input="emit('update:rawInput', ($event.target as HTMLInputElement).value)"
              @keydown.enter.prevent="emit('send-raw')"
            />
            <button class="fp-btn amber" @click="emit('send-raw')">{{ zh ? "发送" : "SEND" }}</button>
          </div>
        </div>
      </div>
    </div>

    <!-- 底部金属混合 PTT 底座 -->
    <footer class="fp-ptt-dock">
      <button
        type="button"
        class="fp-ptt-btn"
        :class="{ tx: isTx }"
        @pointerdown.prevent="onPttPointerDown"
        @pointerup.prevent="onPttPointerUp"
        @pointercancel="onPttPointerCancel"
        @contextmenu.prevent
      >
        {{ isTx ? (zh ? "TX ON AIR · 轻按结束" : "TX ON AIR · TAP TO STOP") : (zh ? "TRANSMIT · 按住 / 轻按" : "TRANSMIT · HOLD / TAP") }}
      </button>
    </footer>
  </section>
</template>

<style scoped>
.fp-chassis {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  border-radius: 16px;
  background: linear-gradient(180deg, #1f242d 0%, #101318 100%);
  border: 1px solid #3e4654;
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.06), 0 12px 32px rgba(0, 0, 0, 0.45);
}

.fp-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 7px 12px;
  border-radius: 10px;
  font-size: 12px;
}
.fp-banner.warn { background: rgba(255, 188, 26, 0.12); border: 1px solid rgba(255, 188, 26, 0.45); }
.fp-banner div { display: flex; flex-direction: column; gap: 2px; }
.fp-banner.warn strong { color: #ffbc1a; }
.fp-banner span { color: #aab4c4; font-size: 11px; }
.fp-banner-btns { display: flex; gap: 6px; flex-wrap: wrap; }

.fp-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 5px 10px;
  border-radius: 10px;
  background: linear-gradient(180deg, #262b34 0%, #15181e 100%);
  border: 1px solid #3e4654;
}
.fp-nameplate { display: flex; flex-direction: column; gap: 1px; }
.fp-brand-row { display: flex; align-items: center; gap: 6px; }
.fp-brand { font-family: ui-monospace, monospace; font-size: 10px; letter-spacing: 0.12em; color: #ffbc1a; font-weight: 800; }
.fp-model { font-size: 13.5px; color: #fff; font-weight: 800; font-family: ui-monospace, monospace; }
.fp-addr { font-family: ui-monospace, monospace; font-size: 9px; padding: 1px 5px; border-radius: 4px; background: rgba(56, 189, 248, 0.16); color: #38bdf8; }
.fp-leds { display: flex; align-items: center; gap: 8px; font-family: ui-monospace, monospace; font-size: 8.5px; color: #6b7688; }
.fp-led { display: flex; align-items: center; gap: 3px; font-weight: 700; color: #aab4c4; }
.fp-led i { width: 5px; height: 5px; border-radius: 999px; display: inline-block; }
.fp-led-sep { color: #8b95a5; }
.fp-led-sep.tx { color: #ff453a; font-weight: 700; }
.fp-led-sep.rx { color: #32e67a; font-weight: 700; }
.fp-tools { display: flex; flex-wrap: wrap; gap: 4px; }

.fp-btn {
  border: 1px solid #3e4654;
  background: linear-gradient(180deg, #2e3440 0%, #191d24 100%);
  color: #dbe2ec;
  border-radius: 6px;
  padding: 4px 8px;
  font-size: 10.5px;
  font-weight: 700;
  font-family: ui-monospace, monospace;
  cursor: pointer;
}
.fp-btn.amber { color: #ffbc1a; }
.fp-btn.cyan { color: #38bdf8; }
.fp-btn.green { color: #32e67a; }
.fp-btn.red { color: #ff453a; border-color: rgba(255, 69, 58, 0.7); }
.fp-btn.active { border-color: #38bdf8; box-shadow: 0 0 8px rgba(56, 189, 248, 0.25); }

.fp-error {
  padding: 6px 10px;
  border-radius: 8px;
  border: 1px solid rgba(255, 69, 58, 0.5);
  background: rgba(255, 69, 58, 0.16);
  color: #ff7b73;
  font-family: ui-monospace, monospace;
  font-size: 11px;
}

.fp-body {
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  gap: 8px;
}
@media (max-width: 980px) {
  .fp-body { grid-template-columns: 1fr; }
}
.fp-left, .fp-right { display: flex; flex-direction: column; gap: 8px; min-width: 0; }

.fp-bezel {
  position: relative;
  border-radius: 14px;
  background: linear-gradient(180deg, #232831 0%, #14171d 100%);
  border: 1px solid #3e4654;
  padding: 10px 12px;
}
.fp-screw {
  position: absolute;
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: linear-gradient(135deg, #5a6373, #1d222b);
  border: 1px solid #0e1115;
}
.fp-screw.tl { top: 5px; left: 5px; }
.fp-screw.tr { top: 5px; right: 5px; }
.fp-screw.bl { bottom: 5px; left: 5px; }
.fp-screw.br { bottom: 5px; right: 5px; }

.fp-lcd {
  border-radius: 10px;
  background: #070b0e;
  border: 1.5px solid #2d3440;
  padding: 8px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.fp-lcd-flags { display: flex; justify-content: space-between; align-items: center; gap: 6px; flex-wrap: wrap; }
.fp-flag-group { display: flex; gap: 4px; flex-wrap: wrap; align-items: center; }
.fp-flag {
  font-family: ui-monospace, monospace;
  font-size: 9px;
  font-weight: 800;
  padding: 1px 5px;
  border-radius: 3px;
  color: #0a0d10;
}
.fp-flag.cyan { background: #38bdf8; }
.fp-flag.amber { background: #ffbc1a; }
.fp-flag.green { background: #32e67a; }
.fp-flag.red { background: #ff453a; }

.fp-sql-pill {
  font-family: ui-monospace, monospace;
  font-size: 8.5px;
  font-weight: 700;
  padding: 1px 5px;
  border-radius: 3px;
  background: #141b22;
  border: 0.5px solid #2b343e;
  color: #6b7688;
}
.fp-sql-pill.open { color: #32e67a; border-color: rgba(50, 230, 122, 0.55); }
.fp-po-pill {
  font-family: ui-monospace, monospace;
  font-size: 9.5px;
  font-weight: 800;
  padding: 1px 5px;
  border-radius: 3px;
  background: rgba(255, 188, 26, 0.14);
  color: #ffbc1a;
}
.fp-po-pill.tx { background: rgba(255, 69, 58, 0.16); color: #ff453a; }

.fp-lcd-foot { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.fp-vfob { font-family: ui-monospace, monospace; font-size: 11px; color: rgba(50, 230, 122, 0.85); }
.fp-vfob.dim { color: #6b7688; }
.fp-micro-row { display: flex; gap: 4px; }
.fp-micro {
  font-family: ui-monospace, monospace;
  font-size: 9px;
  font-weight: 700;
  padding: 3px 6px;
  border-radius: 5px;
  background: #1a2029;
  border: 1px solid #333b48;
  color: #aab4c4;
  cursor: pointer;
}
.fp-micro.red { border-color: #ff453a; color: #ff453a; background: rgba(255, 69, 58, 0.2); }

.fp-lcd-divider {
  height: 1px;
  background: #1f2730;
  margin: 1px 0;
}

.fp-led-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.fp-led-lbl {
  font-family: ui-monospace, monospace;
  font-size: 9px;
  font-weight: 700;
  color: #6b7688;
  white-space: nowrap;
}
.fp-led-bar {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(24, minmax(0, 1fr));
  gap: 2px;
  height: 8px;
}
.fp-led-bar.compact {
  grid-template-columns: repeat(12, minmax(0, 1fr));
  height: 7px;
}
.fp-led-cell {
  border-radius: 1.5px;
  display: block;
  transition: background-color 80ms linear;
}
.fp-led-val {
  font-family: ui-monospace, monospace;
  font-size: 10px;
  font-weight: 800;
  width: 44px;
  text-align: right;
}
.fp-led-val.amber { color: #ffbc1a; }

.fp-tx-led-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}
.fp-compact-meter {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.fp-compact-head {
  display: flex;
  justify-content: space-between;
  font-family: ui-monospace, monospace;
  font-size: 9.5px;
  color: #6b7688;
  font-weight: 700;
}

.fp-deck {
  border-radius: 14px;
  background: linear-gradient(180deg, #1f242c 0%, #12151b 100%);
  border: 1px solid #3e4654;
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.fp-deck-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.fp-deck-lbl { font-family: ui-monospace, monospace; font-size: 9px; font-weight: 700; letter-spacing: 0.1em; color: #6b7688; }
.fp-step-strip { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; }

.fp-hw-key {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 5px 9px;
  border-radius: 7px;
  background: linear-gradient(180deg, #2e3440 0%, #191d24 100%);
  border: 1px solid #3e4654;
  color: #dbe2ec;
  font-family: ui-monospace, monospace;
  font-size: 11px;
  font-weight: 700;
  cursor: pointer;
}
.fp-hw-key i { width: 10px; height: 3px; border-radius: 2px; background: #3a414e; display: inline-block; }
.fp-hw-key.active { border-color: rgba(255, 188, 26, 0.7); color: #ffbc1a; }
.fp-hw-key.active i { background: #ffbc1a; }
.fp-hw-key.active.cyan { border-color: rgba(56, 189, 248, 0.7); color: #38bdf8; }
.fp-hw-key.active.cyan i { background: #38bdf8; }
.fp-hw-key.active.green { border-color: rgba(50, 230, 122, 0.7); color: #32e67a; }
.fp-hw-key.active.green i { background: #32e67a; }
.fp-hw-key.active.red { border-color: rgba(255, 69, 58, 0.7); color: #ff453a; }
.fp-hw-key.active.red i { background: #ff453a; }

.fp-dial-row { display: flex; align-items: center; justify-content: space-evenly; gap: 10px; }
.fp-side-keys { display: flex; flex-direction: column; gap: 10px; }
.fp-round-btn {
  width: 68px;
  height: 46px;
  border-radius: 9px;
  background: linear-gradient(180deg, #2e3440 0%, #191d24 100%);
  border: 1px solid #3e4654;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  cursor: pointer;
  color: #fff;
  font-family: ui-monospace, monospace;
}
.fp-round-btn small { font-size: 8px; color: #6b7688; font-weight: 700; }
.fp-round-btn i { width: 18px; height: 2.5px; border-radius: 2px; background: #3a414e; }
.fp-round-btn strong { font-size: 11px; }
.fp-round-btn.active.cyan { border-color: rgba(56, 189, 248, 0.7); color: #38bdf8; }
.fp-round-btn.active.cyan i { background: #38bdf8; }
.fp-round-btn.active.amber { border-color: rgba(255, 188, 26, 0.7); color: #ffbc1a; }
.fp-round-btn.active.amber i { background: #ffbc1a; }

.fp-dial-wrap { position: relative; width: 164px; height: 164px; display: grid; place-items: center; touch-action: none; }
.fp-dial-canvas { width: 164px; height: 164px; cursor: grab; display: block; }
.fp-dial-canvas:active { cursor: grabbing; }
.fp-dial-center {
  position: absolute;
  pointer-events: none;
  font-family: ui-monospace, monospace;
  font-size: 10px;
  font-weight: 800;
  letter-spacing: 0.14em;
  color: #6b7688;
}
.fp-dial-center.locked { color: #ffbc1a; }

.fp-knob-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
.fp-pot {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  cursor: ns-resize;
  user-select: none;
  touch-action: none;
}
.fp-pot-lbl { font-size: 10px; color: #aab4c4; font-weight: 600; }
.fp-pot-svg { width: 64px; height: 64px; }
.fp-pot strong { font-family: ui-monospace, monospace; font-size: 10px; }

.fp-key-wrap { display: flex; flex-wrap: wrap; gap: 6px; }
.fp-power-btns { display: flex; gap: 6px; }

.fp-console-box {
  background: #070b0e;
  border: 1px solid #2d3440;
  border-radius: 8px;
  padding: 8px;
  height: 132px;
  overflow-y: auto;
  font-family: ui-monospace, monospace;
  font-size: 11px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.fp-console-empty { color: #6b7688; }
.fp-log { display: flex; gap: 6px; line-height: 1.35; }
.fp-log[data-dir="TX"] { color: #ffbc1a; }
.fp-log[data-dir="RX"] { color: #32e67a; }
.fp-log[data-dir="SYS"] { color: #38bdf8; }
.fp-raw-row { display: flex; gap: 8px; }
.fp-raw-row input {
  flex: 1;
  background: #070b0e;
  border: 1px solid #3e4654;
  border-radius: 7px;
  color: #f7f2e8;
  padding: 6px 10px;
  font-family: ui-monospace, monospace;
  font-size: 11px;
}

.fp-ptt-dock {
  display: flex;
  align-items: center;
  padding: 10px 12px;
  border-radius: 12px;
  background: linear-gradient(180deg, #252b34 0%, #14171d 100%);
  border: 1px solid #3e4654;
}
.fp-ptt-btn {
  width: 100%;
  height: 46px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.5);
  background: linear-gradient(180deg, #2563eb 0%, #1d4ed8 100%);
  color: #fff;
  font-family: ui-monospace, monospace;
  font-size: 13px;
  font-weight: 800;
  letter-spacing: 0.06em;
  cursor: pointer;
  user-select: none;
  touch-action: none;
  transition: transform 90ms ease, box-shadow 90ms ease;
}
.fp-ptt-btn.tx {
  border-color: rgba(255, 69, 58, 0.8);
  background: linear-gradient(180deg, #ef4444 0%, #b91c1c 100%);
  transform: scale(0.985);
  box-shadow: 0 0 16px rgba(255, 69, 58, 0.35);
}
</style>
