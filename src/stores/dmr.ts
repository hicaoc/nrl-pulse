import { defineStore } from "pinia";
import { ref } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  dmrConnect,
  dmrDisconnect,
  dmrNetworkPresets,
  dmrSaveConfig,
  dmrSelectSlot,
  dmrSetDualSlotMonitor,
  dmrSetFavorites,
  dmrSetRxPlay,
  dmrSetTalkgroup,
  dmrStateSnapshot,
  dmrUpdateRadioId,
  onDmrAudioState,
  onDmrSnapshot,
} from "@/lib/tauri";
import type {
  DmrConfig,
  DmrNetworkPreset,
  DmrStateSnapshot,
  DmrTalkgroup,
} from "@/types";

function createDefaultSnapshot(): DmrStateSnapshot {
  return {
    config: {
      callsign: "N0CALL",
      dmrId: 0,
      password: "mmdvm",
      server: "dmr.nrlptt.com",
      port: 62031,
      networkType: "nrl-dmr",
      colorCode: 1,
      slot: 2,
      slot1Talkgroup: 4601,
      slot2Talkgroup: 46001,
      slot1Name: "",
      slot2Name: "",
      dualSlotMonitor: true,
      essid: 0,
      module: "",
      bmOptions: "",
      favoriteTalkgroups: [
        { id: 46001, name: "" },
        { id: 4601, name: "" },
        { id: 46025, name: "" },
      ],
      rxPlay: true,
      radioIdSourceUrl: "https://radioid.net/static/user.csv",
    },
    computedEssid: 0,
    connection: "disconnected",
    lastError: null,
    rxFrames: 0,
    txFrames: 0,
    isTransmitting: false,
    activeSlot1: null,
    activeSlot2: null,
    recentCalls: [],
    logs: [],
    radioIdCount: 0,
    radioIdUpdatedAtMs: null,
  };
}

export const useDmrStore = defineStore("dmr", () => {
  const snapshot = ref<DmrStateSnapshot>(createDefaultSnapshot());
  const presets = ref<DmrNetworkPreset[]>([]);
  const rxLevelSlot1 = ref(0);
  const rxLevelSlot2 = ref(0);
  const txLevel = ref(0);
  const busy = ref(false);
  const radioIdBusy = ref(false);
  const actionError = ref("");

  let unlistenSnap: UnlistenFn | null = null;
  let unlistenAudio: UnlistenFn | null = null;
  let rxDecayTimer: ReturnType<typeof setInterval> | null = null;
  let lastRxSlot1At = 0;
  let lastRxSlot2At = 0;
  let lastTxAt = 0;

  async function init() {
    try {
      const [snap, list] = await Promise.all([dmrStateSnapshot(), dmrNetworkPresets()]);
      snapshot.value = snap;
      presets.value = list;
    } catch (err) {
      actionError.value = String(err);
    }
    if (!unlistenSnap) {
      unlistenSnap = await onDmrSnapshot((next) => {
        snapshot.value = next;
        if (!next.activeSlot1) rxLevelSlot1.value = 0;
        if (!next.activeSlot2) rxLevelSlot2.value = 0;
        if (!next.isTransmitting) txLevel.value = 0;
      });
    }
    if (!unlistenAudio) {
      unlistenAudio = await onDmrAudioState((ev) => {
        const now = Date.now();
        if (ev.slot === 1) {
          rxLevelSlot1.value = ev.rxLevel;
          lastRxSlot1At = now;
        } else if (ev.slot === 2) {
          rxLevelSlot2.value = ev.rxLevel;
          lastRxSlot2At = now;
        }
        if (ev.txLevel > 0 || now - lastTxAt > 120) {
          txLevel.value = ev.txLevel;
          if (ev.txLevel > 0) lastTxAt = now;
        }
      });
    }
    if (!rxDecayTimer) {
      rxDecayTimer = setInterval(() => {
        const now = Date.now();
        if (now - lastRxSlot1At > 600) rxLevelSlot1.value = 0;
        if (now - lastRxSlot2At > 600) rxLevelSlot2.value = 0;
        if (now - lastTxAt > 400) txLevel.value = 0;
      }, 200);
    }
  }

  function dispose() {
    unlistenSnap?.();
    unlistenSnap = null;
    unlistenAudio?.();
    unlistenAudio = null;
    if (rxDecayTimer) {
      clearInterval(rxDecayTimer);
      rxDecayTimer = null;
    }
  }

  async function connect() {
    busy.value = true;
    actionError.value = "";
    try {
      snapshot.value = await dmrConnect();
    } catch (err) {
      actionError.value = String(err);
      throw err;
    } finally {
      busy.value = false;
    }
  }

  async function disconnect() {
    busy.value = true;
    actionError.value = "";
    try {
      snapshot.value = await dmrDisconnect();
    } catch (err) {
      actionError.value = String(err);
    } finally {
      busy.value = false;
    }
  }

  async function saveConfig(next: DmrConfig) {
    busy.value = true;
    actionError.value = "";
    try {
      snapshot.value = await dmrSaveConfig(next);
    } catch (err) {
      actionError.value = String(err);
      throw err;
    } finally {
      busy.value = false;
    }
  }

  async function selectSlot(slot: 1 | 2) {
    snapshot.value = await dmrSelectSlot(slot);
  }

  async function setTalkgroup(slot: number, tgId: number, name = "", saveToFavorites = false) {
    actionError.value = "";
    try {
      snapshot.value = await dmrSetTalkgroup(slot, tgId, name, saveToFavorites);
    } catch (err) {
      actionError.value = String(err);
      throw err;
    }
  }

  async function setFavorites(favorites: DmrTalkgroup[]) {
    actionError.value = "";
    try {
      snapshot.value = await dmrSetFavorites(favorites);
    } catch (err) {
      actionError.value = String(err);
      throw err;
    }
  }

  async function setDualSlotMonitor(enabled: boolean) {
    snapshot.value = await dmrSetDualSlotMonitor(enabled);
  }

  async function setRxPlay(enabled: boolean) {
    snapshot.value = await dmrSetRxPlay(enabled);
  }

  async function updateRadioId() {
    radioIdBusy.value = true;
    actionError.value = "";
    try {
      snapshot.value = await dmrUpdateRadioId();
    } catch (err) {
      actionError.value = String(err);
      throw err;
    } finally {
      radioIdBusy.value = false;
    }
  }

  return {
    snapshot,
    presets,
    rxLevelSlot1,
    rxLevelSlot2,
    txLevel,
    busy,
    radioIdBusy,
    actionError,
    init,
    dispose,
    connect,
    disconnect,
    saveConfig,
    selectSlot,
    setTalkgroup,
    setFavorites,
    setDualSlotMonitor,
    setRxPlay,
    updateRadioId,
  };
});
