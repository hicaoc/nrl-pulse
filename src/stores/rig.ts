import { computed, ref } from "vue";
import { defineStore } from "pinia";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { onRigComRx, onRigJsonRx, sendRadioJsonText, sendSerialTunnelBytes } from "@/lib/tauri";
import { DEFAULT_RIG_PROFILE, getRigProfileById } from "@/lib/rig/catalog";
import { tuneFrequency } from "@/lib/rig/civCodec";
import { DemoRigDriver } from "@/lib/rig/demoRigDriver";
import { IcomCivDriver } from "@/lib/rig/icomCivDriver";
import {
  createInitialRigState,
  type RigFavorite,
  type RigSliderKind,
  type RigState,
  type RigToggleKind,
  type RigUiSkin,
  type RigUserConfig,
} from "@/lib/rig/models";
import { YaesuJsonDriver } from "@/lib/rig/yaesuJsonDriver";

const CONFIG_KEY = "nrl-pulse-rig-config";
const FAVORITES_KEY = "nrl-pulse-rig-favorites";

const DEFAULT_FAVORITES: RigFavorite[] = [
  { id: "fav-40m-ssb", label: "中文 SSB", frequencyHz: 7_080_000, mode: "LSB" },
  { id: "fav-20m-dx", label: "20m DX", frequencyHz: 14_270_000, mode: "USB" },
  { id: "fav-20m-ft8", label: "FT8", frequencyHz: 14_074_000, mode: "USB" },
];

function loadConfig(): RigUserConfig {
  try {
    const raw = localStorage.getItem(CONFIG_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<RigUserConfig>;
      const profile = getRigProfileById(parsed.selectedProfileId || DEFAULT_RIG_PROFILE.id);
      return {
        selectedProfileId: profile.id,
        civAddress: typeof parsed.civAddress === "number" ? parsed.civAddress & 0xff : profile.defaultCivAddress,
        controllerAddress: typeof parsed.controllerAddress === "number" ? parsed.controllerAddress & 0xff : 0xe0,
        baudRate: typeof parsed.baudRate === "number" ? parsed.baudRate : profile.defaultBaudRate,
        pttPolicy: profile.capabilities.supportsSoftPtt
          ? parsed.pttPolicy === "CIV_AND_NRL"
            ? "CIV_AND_NRL"
            : "HARDWARE_ONLY"
          : "HARDWARE_ONLY",
        pollIntervalMs: typeof parsed.pollIntervalMs === "number" ? Math.max(0, parsed.pollIntervalMs) : 1000,
        filterEcho: typeof parsed.filterEcho === "boolean" ? parsed.filterEcho : true,
        uiSkin: parsed.uiSkin === "MODERN_CARD" ? "MODERN_CARD" : "REALISTIC_PANEL",
        demoMode: typeof parsed.demoMode === "boolean" ? parsed.demoMode : false,
      };
    }
  } catch {
    // ignore corrupt storage
  }
  return {
    selectedProfileId: DEFAULT_RIG_PROFILE.id,
    civAddress: DEFAULT_RIG_PROFILE.defaultCivAddress,
    controllerAddress: 0xe0,
    baudRate: DEFAULT_RIG_PROFILE.defaultBaudRate,
    pttPolicy: DEFAULT_RIG_PROFILE.defaultPttPolicy,
    pollIntervalMs: 1000,
    filterEcho: true,
    uiSkin: "REALISTIC_PANEL",
    demoMode: false,
  };
}

function loadFavorites(): RigFavorite[] {
  try {
    const raw = localStorage.getItem(FAVORITES_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as RigFavorite[];
      if (Array.isArray(parsed)) return parsed;
    }
  } catch {
    // ignore corrupt storage
  }
  return [...DEFAULT_FAVORITES];
}

export const useRigStore = defineStore("rig", () => {
  const config = ref<RigUserConfig>(loadConfig());
  const state = ref<RigState>(createInitialRigState(getRigProfileById(config.value.selectedProfileId)));
  const favorites = ref<RigFavorite[]>(loadFavorites());
  const attached = ref(false);

  const activeProfile = computed(() => getRigProfileById(config.value.selectedProfileId));

  let demoDriver: DemoRigDriver | null = null;
  let civDriver: IcomCivDriver | null = null;
  let yaesuDriver: YaesuJsonDriver | null = null;
  let unlistenCom: UnlistenFn | null = null;
  let unlistenJson: UnlistenFn | null = null;

  function persistConfig() {
    try {
      localStorage.setItem(CONFIG_KEY, JSON.stringify(config.value));
    } catch {
      // ignore storage errors
    }
  }

  function persistFavorites() {
    try {
      localStorage.setItem(FAVORITES_KEY, JSON.stringify(favorites.value));
    } catch {
      // ignore storage errors
    }
  }

  function rebuildDriver(reattach: boolean) {
    demoDriver?.close();
    demoDriver = null;
    civDriver?.close();
    civDriver = null;
    yaesuDriver?.close();
    yaesuDriver = null;

    const profile = getRigProfileById(config.value.selectedProfileId);
    if (config.value.demoMode) {
      demoDriver = new DemoRigDriver(
        profile,
        config.value,
        (next) => {
          state.value = next;
        },
      );
      if (reattach) demoDriver.attach();
    } else if (profile.protocol === "ICOM_CIV") {
      civDriver = new IcomCivDriver(
        profile,
        config.value,
        async (bytes) => {
          await sendSerialTunnelBytes(bytes);
        },
        (next) => {
          state.value = next;
        },
      );
      if (reattach) civDriver.attach();
    } else {
      yaesuDriver = new YaesuJsonDriver(
        profile,
        async (text) => {
          await sendRadioJsonText(text);
        },
        (next) => {
          state.value = next;
        },
      );
      if (reattach) yaesuDriver.attach();
    }
  }

  rebuildDriver(false);

  async function initListeners() {
    if (!unlistenCom) {
      unlistenCom = await onRigComRx((bytes) => {
        if (!config.value.demoMode && civDriver) civDriver.onIncomingBytes(bytes);
      });
    }
    if (!unlistenJson) {
      unlistenJson = await onRigJsonRx((text) => {
        if (!config.value.demoMode && yaesuDriver) yaesuDriver.handleIncoming(text);
      });
    }
  }

  function disposeListeners() {
    unlistenCom?.();
    unlistenCom = null;
    unlistenJson?.();
    unlistenJson = null;
    detach();
    demoDriver?.close();
    civDriver?.close();
    yaesuDriver?.close();
  }

  function attach() {
    attached.value = true;
    demoDriver?.attach();
    civDriver?.attach();
    yaesuDriver?.attach();
  }

  function detach() {
    attached.value = false;
    demoDriver?.detach();
    civDriver?.detach();
    yaesuDriver?.detach();
  }

  function selectProfile(profileId: string) {
    const profile = getRigProfileById(profileId);
    const prev = config.value;
    config.value = {
      ...prev,
      selectedProfileId: profile.id,
      civAddress: profile.defaultCivAddress,
      baudRate: profile.defaultBaudRate,
      pttPolicy: profile.capabilities.supportsSoftPtt
        ? prev.selectedProfileId === profile.id
          ? prev.pttPolicy
          : profile.defaultPttPolicy
        : "HARDWARE_ONLY",
    };
    persistConfig();
    rebuildDriver(attached.value);
  }

  function selectSkin(skin: RigUiSkin) {
    if (config.value.uiSkin === skin) return;
    config.value = { ...config.value, uiSkin: skin };
    persistConfig();
  }

  function setDemoMode(enabled: boolean) {
    if (config.value.demoMode === enabled) return;
    config.value = { ...config.value, demoMode: enabled };
    persistConfig();
    rebuildDriver(attached.value);
  }

  function updateConfig(next: RigUserConfig) {
    const prev = config.value;
    const profile = getRigProfileById(next.selectedProfileId);
    const sanitized: RigUserConfig = {
      ...next,
      civAddress: next.civAddress & 0xff,
      controllerAddress: next.controllerAddress & 0xff,
      pttPolicy: profile.capabilities.supportsSoftPtt ? next.pttPolicy : "HARDWARE_ONLY",
      pollIntervalMs: Math.max(0, next.pollIntervalMs),
    };
    const onlySkinChanged =
      sanitized.selectedProfileId === prev.selectedProfileId &&
      sanitized.civAddress === prev.civAddress &&
      sanitized.controllerAddress === prev.controllerAddress &&
      sanitized.baudRate === prev.baudRate &&
      sanitized.pttPolicy === prev.pttPolicy &&
      sanitized.pollIntervalMs === prev.pollIntervalMs &&
      sanitized.filterEcho === prev.filterEcho &&
      sanitized.demoMode === prev.demoMode;
    if (onlySkinChanged) {
      selectSkin(sanitized.uiSkin);
      return;
    }
    config.value = sanitized;
    persistConfig();
    rebuildDriver(attached.value);
  }

  function onVoiceTransmittingChanged(tx: boolean) {
    if (demoDriver) demoDriver.setVoiceTransmitting(tx);
    else if (civDriver) civDriver.setVoiceTransmitting(tx);
    else if (yaesuDriver) yaesuDriver.setManualPtt(tx);
  }

  function dispatchCommand(operation: string, value = "", secondaryValue = "") {
    const serialDriver = demoDriver ?? civDriver;
    if (serialDriver) {
      switch (operation) {
        case "sync": serialDriver.syncNow(); break;
        case "frequency": {
          const hz = Number(value);
          if (Number.isFinite(hz)) serialDriver.setFrequency(hz);
          break;
        }
        case "tune": {
          const next = tuneFrequency(
            state.value.frequencyHz,
            value,
            parseInt(secondaryValue, 10) || 0,
            state.value.frequencyMinHz,
            state.value.frequencyMaxHz,
          );
          serialDriver.setFrequency(next);
          break;
        }
        case "mode":
          serialDriver.setMode(value, secondaryValue ? parseInt(secondaryValue, 10) : undefined);
          break;
        case "vfo":
          if (value === "A" || value === "B") serialDriver.selectVfo(value);
          else if (value === "SWAP") serialDriver.swapVfo();
          else if (value === "EQ") serialDriver.equalizeVfo();
          break;
        case "split":
          serialDriver.setSplit(value === "true" || value === "1");
          break;
        case "toggle":
          serialDriver.setToggle(value as RigToggleKind, parseInt(secondaryValue, 10) || 0);
          break;
        case "slider":
          serialDriver.setSlider(value as RigSliderKind, parseInt(secondaryValue, 10) || 0);
          break;
        case "power":
          serialDriver.setRigPower(value === "true" || value === "1");
          break;
        case "raw":
          serialDriver.sendRaw(value);
          break;
        case "softPtt":
          serialDriver.setSoftPtt(value === "true" || value === "1");
          break;
      }
      return;
    }

    if (yaesuDriver) {
      switch (operation) {
        case "sync": yaesuDriver.syncNow(); break;
        case "frequency": {
          const hz = Number(value);
          if (Number.isFinite(hz)) yaesuDriver.setFrequency(hz);
          break;
        }
        case "tune": {
          const next = tuneFrequency(
            state.value.frequencyHz,
            value,
            parseInt(secondaryValue, 10) || 0,
            state.value.frequencyMinHz,
            state.value.frequencyMaxHz,
          );
          yaesuDriver.setFrequency(next);
          break;
        }
        case "mode": yaesuDriver.setMode(value); break;
        case "toggle": yaesuDriver.setToggle(value as RigToggleKind, parseInt(secondaryValue, 10) || 0); break;
        case "slider": yaesuDriver.setSlider(value as RigSliderKind, parseInt(secondaryValue, 10) || 0); break;
        case "raw": yaesuDriver.sendRawCat(value); break;
        case "softPtt": yaesuDriver.setManualPtt(value === "true" || value === "1"); break;
      }
    }
  }

  function clearSerialLog() {
    demoDriver?.clearSerialLog();
    civDriver?.clearSerialLog();
  }

  function addCurrentFavorite() {
    const hz = state.value.frequencyHz;
    const mode = state.value.mode;
    if (favorites.value.some((f) => f.frequencyHz === hz && f.mode === mode)) return;
    favorites.value = [
      ...favorites.value,
      {
        id: `fav-${Date.now()}`,
        label: `${(hz / 1_000_000).toFixed(3)} MHz`,
        frequencyHz: hz,
        mode,
      },
    ];
    persistFavorites();
  }

  function deleteFavorite(id: string) {
    favorites.value = favorites.value.filter((f) => f.id !== id);
    persistFavorites();
  }

  function selectFavorite(fav: RigFavorite) {
    dispatchCommand("frequency", String(fav.frequencyHz));
    dispatchCommand("mode", fav.mode);
  }

  return {
    config,
    state,
    favorites,
    attached,
    activeProfile,
    initListeners,
    disposeListeners,
    attach,
    detach,
    selectProfile,
    selectSkin,
    setDemoMode,
    updateConfig,
    dispatchCommand,
    onVoiceTransmittingChanged,
    clearSerialLog,
    addCurrentFavorite,
    deleteFavorite,
    selectFavorite,
  };
});
