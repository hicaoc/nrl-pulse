<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { useDmrStore } from "@/stores/dmr";
import type { DmrConfig, DmrTalkgroup } from "@/types";

const props = defineProps<{
  language: "zh" | "en";
  isTransmitting: boolean;
  pttKeyLabel: string;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "ptt-down"): void;
  (e: "ptt-up"): void;
}>();

const dmr = useDmrStore();
const zh = computed(() => props.language === "zh");

const showSettings = ref(false);
const showFavEditor = ref(false);
const editingFavOldId = ref<number | null>(null);
const favIdInput = ref("");
const favNameInput = ref("");

const tgSearch = ref("");
const manualTgId = ref("");
const manualTgName = ref("");
const manualSaveFav = ref(false);
const historyTab = ref<"calls" | "logs">("calls");
const pttLocked = ref(false);
const localError = ref("");

const draft = ref<DmrConfig>({ ...dmr.snapshot.config, favoriteTalkgroups: [...dmr.snapshot.config.favoriteTalkgroups] });

function syncDraft() {
  draft.value = {
    ...dmr.snapshot.config,
    favoriteTalkgroups: dmr.snapshot.config.favoriteTalkgroups.map((t) => ({ ...t })),
  };
}

watch(
  () => showSettings.value,
  (open) => {
    if (open) {
      syncDraft();
      localError.value = "";
    }
  },
);

const isConnected = computed(() => dmr.snapshot.connection === "connected");
const isBusyConn = computed(() =>
  ["connecting", "authenticating", "configuring", "reconnecting"].includes(dmr.snapshot.connection),
);
const activeSlot = computed(() => (dmr.snapshot.config.slot === 1 ? 1 : 2));
const activeTgId = computed(() =>
  activeSlot.value === 1 ? dmr.snapshot.config.slot1Talkgroup : dmr.snapshot.config.slot2Talkgroup,
);
const activeTgName = computed(() => {
  const id = activeTgId.value;
  const fav = dmr.snapshot.config.favoriteTalkgroups.find((t) => t.id === id);
  if (fav?.name?.trim()) return fav.name.trim();
  return (activeSlot.value === 1 ? dmr.snapshot.config.slot1Name : dmr.snapshot.config.slot2Name) || "";
});

const needsDmrId = computed(() => dmr.snapshot.config.dmrId <= 0 || dmr.snapshot.config.dmrId > 0xffffff);

const connLabel = computed(() => {
  const map: Record<string, [string, string]> = {
    connected: ["已连接", "Connected"],
    connecting: ["连接中", "Connecting"],
    authenticating: ["鉴权中", "Auth"],
    configuring: ["配置中", "Config"],
    reconnecting: ["重连中", "Reconnecting"],
    error: ["错误", "Error"],
    disconnected: ["未连接", "Offline"],
  };
  const pair = map[dmr.snapshot.connection] ?? ["未连接", "Offline"];
  return zh.value ? pair[0] : pair[1];
});

const activePreset = computed(() =>
  dmr.presets.find((p) => p.id === draft.value.networkType) ?? dmr.presets[0] ?? null,
);

const currentNetworkLabel = computed(() => {
  const p = dmr.presets.find((x) => x.id === dmr.snapshot.config.networkType);
  return p?.displayName ?? dmr.snapshot.config.networkType.toUpperCase();
});

const computedDraftEssid = computed(() => {
  const id = Math.max(0, Math.min(0xffffff, Math.floor(Number(draft.value.dmrId) || 0)));
  const ext = Math.max(0, Math.min(100, Math.floor(Number(draft.value.essid) || 0)));
  if (ext === 0) return id;
  return id * 100 + ext - 1;
});

const filteredFavorites = computed(() => {
  const list = dmr.snapshot.config.favoriteTalkgroups;
  const q = tgSearch.value.trim().toLowerCase();
  if (!q) return list;
  return list.filter((t) => String(t.id).includes(q) || t.name.toLowerCase().includes(q));
});

const slot1Name = computed(() => {
  const id = dmr.snapshot.config.slot1Talkgroup;
  return (
    dmr.snapshot.config.favoriteTalkgroups.find((t) => t.id === id)?.name.trim() ||
    dmr.snapshot.config.slot1Name ||
    ""
  );
});

const slot2Name = computed(() => {
  const id = dmr.snapshot.config.slot2Talkgroup;
  return (
    dmr.snapshot.config.favoriteTalkgroups.find((t) => t.id === id)?.name.trim() ||
    dmr.snapshot.config.slot2Name ||
    ""
  );
});

const radioIdUpdatedText = computed(() => {
  const ms = dmr.snapshot.radioIdUpdatedAtMs;
  if (!ms) return zh.value ? "未更新" : "Not updated";
  return new Date(ms).toLocaleString();
});

function selectNetworkPreset(id: string) {
  const preset = dmr.presets.find((p) => p.id === id);
  if (!preset) return;
  draft.value.networkType = preset.id;
  if (preset.defaultServer) draft.value.server = preset.defaultServer;
  if (preset.defaultPort) draft.value.port = preset.defaultPort;
  if (preset.id !== "xlx") draft.value.module = "";
}

async function toggleConnect() {
  localError.value = "";
  try {
    if (isConnected.value || isBusyConn.value) {
      if (pttLocked.value) {
        pttLocked.value = false;
        emit("ptt-up");
      }
      await dmr.disconnect();
    } else {
      if (needsDmrId.value) {
        showSettings.value = true;
        localError.value = zh.value
          ? "请先填写有效的 DMR ID（1–16777215）"
          : "Please enter a valid DMR ID (1–16777215)";
        return;
      }
      await dmr.connect();
    }
  } catch (err) {
    localError.value = String(err);
  }
}

async function applyManualTg() {
  localError.value = "";
  const id = parseInt(manualTgId.value.replace(/[^0-9]/g, ""), 10);
  if (!Number.isFinite(id) || id < 1 || id > 0xffffff) {
    localError.value = zh.value ? "TG ID 范围应为 1–16777215" : "TG ID must be 1–16777215";
    return;
  }
  try {
    await dmr.setTalkgroup(
      activeSlot.value,
      id,
      manualSaveFav.value ? manualTgName.value.trim() : "",
      manualSaveFav.value,
    );
    manualTgId.value = "";
    manualTgName.value = "";
    manualSaveFav.value = false;
  } catch (err) {
    localError.value = String(err);
  }
}

async function pickFavorite(tg: DmrTalkgroup) {
  localError.value = "";
  try {
    await dmr.setTalkgroup(activeSlot.value, tg.id, tg.name, false);
  } catch (err) {
    localError.value = String(err);
  }
}

function openAddFav() {
  editingFavOldId.value = null;
  favIdInput.value = "";
  favNameInput.value = "";
  showFavEditor.value = true;
}

function openEditFav(tg: DmrTalkgroup) {
  editingFavOldId.value = tg.id;
  favIdInput.value = String(tg.id);
  favNameInput.value = tg.name;
  showFavEditor.value = true;
}

async function saveFavEditor() {
  const id = parseInt(favIdInput.value.replace(/[^0-9]/g, ""), 10);
  if (!Number.isFinite(id) || id < 1 || id > 0xffffff) {
    localError.value = zh.value ? "TG ID 范围应为 1–16777215" : "TG ID must be 1–16777215";
    return;
  }
  const name = favNameInput.value.trim();
  const list = [...dmr.snapshot.config.favoriteTalkgroups];
  if (editingFavOldId.value !== null) {
    const idx = list.findIndex((t) => t.id === editingFavOldId.value);
    if (idx >= 0) list[idx] = { id, name };
    else list.push({ id, name });
  } else {
    if (list.some((t) => t.id === id)) {
      localError.value = zh.value ? "该 TG ID 已存在于常用列表中" : "TG ID already exists";
      return;
    }
    list.push({ id, name });
  }
  try {
    await dmr.setFavorites(list);
    showFavEditor.value = false;
  } catch (err) {
    localError.value = String(err);
  }
}

async function deleteFav(id: number) {
  const list = dmr.snapshot.config.favoriteTalkgroups.filter((t) => t.id !== id);
  await dmr.setFavorites(list);
}

async function saveSettings() {
  localError.value = "";
  try {
    const next: DmrConfig = {
      ...draft.value,
      callsign: draft.value.callsign.trim().toUpperCase(),
      dmrId: Math.max(0, Math.min(0xffffff, Math.floor(Number(draft.value.dmrId) || 0))),
      port: Math.max(1, Math.min(65535, Math.floor(Number(draft.value.port) || 62031))),
      colorCode: Math.max(0, Math.min(15, Math.floor(Number(draft.value.colorCode) || 0))),
      essid: Math.max(0, Math.min(100, Math.floor(Number(draft.value.essid) || 0))),
      favoriteTalkgroups: dmr.snapshot.config.favoriteTalkgroups,
      slot: dmr.snapshot.config.slot,
      slot1Talkgroup: dmr.snapshot.config.slot1Talkgroup,
      slot2Talkgroup: dmr.snapshot.config.slot2Talkgroup,
      slot1Name: dmr.snapshot.config.slot1Name,
      slot2Name: dmr.snapshot.config.slot2Name,
      dualSlotMonitor: dmr.snapshot.config.dualSlotMonitor,
      rxPlay: dmr.snapshot.config.rxPlay,
    };
    await dmr.saveConfig(next);
    showSettings.value = false;
  } catch (err) {
    localError.value = String(err);
  }
}

async function runRadioIdUpdate() {
  localError.value = "";
  try {
    await dmr.saveConfig({ ...dmr.snapshot.config, radioIdSourceUrl: draft.value.radioIdSourceUrl.trim() });
    await dmr.updateRadioId();
  } catch (err) {
    localError.value = String(err);
  }
}

function handlePttDown() {
  if (!isConnected.value || pttLocked.value) return;
  emit("ptt-down");
}

function handlePttUp() {
  if (pttLocked.value) return;
  emit("ptt-up");
}

function togglePttLock() {
  if (!isConnected.value) return;
  pttLocked.value = !pttLocked.value;
  if (pttLocked.value && !props.isTransmitting) emit("ptt-down");
  else if (!pttLocked.value && props.isTransmitting) emit("ptt-up");
}

watch(isConnected, (ok) => {
  if (!ok && pttLocked.value) {
    pttLocked.value = false;
    emit("ptt-up");
  }
});

function formatDuration(ms: number): string {
  return `${Math.max(0.1, ms / 1000).toFixed(1)}s`;
}
</script>

<template>
  <section class="dmr-shell">
    <!-- 顶部状态与控制栏 -->
    <header class="card dmr-header">
      <div class="dmr-title-group" @click="showSettings = true">
        <div class="dmr-brand-badge">DMR</div>
        <div>
          <div class="dmr-title-row">
            <strong>{{ currentNetworkLabel }}</strong>
            <span class="dmr-pill">{{ dmr.snapshot.config.callsign }}</span>
            <span v-if="dmr.snapshot.config.dmrId > 0" class="dmr-pill mono">
              ID {{ dmr.snapshot.config.dmrId }}
              <template v-if="dmr.snapshot.config.essid > 0">
                → {{ dmr.snapshot.computedEssid }}
              </template>
            </span>
          </div>
          <div class="dmr-status-row">
            <span class="dmr-dot" :data-state="dmr.snapshot.connection"></span>
            <span>
              {{ connLabel }} · {{ dmr.snapshot.config.server }}:{{ dmr.snapshot.config.port }}
              · CC{{ dmr.snapshot.config.colorCode }}
              · RX {{ dmr.snapshot.rxFrames }} / TX {{ dmr.snapshot.txFrames }}
            </span>
          </div>
        </div>
      </div>

      <div class="dmr-header-actions">
        <button
          class="primary-btn compact"
          :class="{ 'dmr-btn-disconnect': isConnected || isBusyConn }"
          :disabled="dmr.busy"
          @click="toggleConnect"
        >
          {{ isConnected ? (zh ? "断开" : "Disconnect") : isBusyConn ? (zh ? "取消连接" : "Cancel") : (zh ? "连接" : "Connect") }}
        </button>
        <button
          class="ghost-btn compact-ghost"
          :class="{ 'status-connected': dmr.snapshot.config.dualSlotMonitor }"
          @click="dmr.setDualSlotMonitor(!dmr.snapshot.config.dualSlotMonitor)"
        >
          {{ zh ? "双时隙" : "Dual TS" }}
        </button>
        <button
          class="ghost-btn compact-ghost"
          :class="{ 'status-connected': !dmr.snapshot.config.rxPlay }"
          @click="dmr.setRxPlay(!dmr.snapshot.config.rxPlay)"
        >
          {{ dmr.snapshot.config.rxPlay ? (zh ? "播放开" : "RX On") : (zh ? "已静音" : "Muted") }}
        </button>
        <button class="ghost-btn compact-ghost" @click="showSettings = true">
          {{ zh ? "参数设置" : "Settings" }}
        </button>
        <button class="ghost-btn compact-ghost" @click="emit('close')">
          {{ zh ? "返回" : "Back" }}
        </button>
      </div>
    </header>

    <!-- 提示与错误横幅 -->
    <div v-if="needsDmrId" class="dmr-banner">
      <div>
        <strong>{{ zh ? "尚未配置 DMR ID" : "DMR ID not configured" }}</strong>
        <span>{{ zh ? "请在参数设置中填写你的 DMR ID（1–16777215）及网络密码后再连接。" : "Set your DMR ID (1–16777215) and hotspot password in Settings before connecting." }}</span>
      </div>
      <button class="primary-btn compact" @click="showSettings = true">
        {{ zh ? "去配置" : "Configure" }}
      </button>
    </div>

    <div v-if="localError || dmr.actionError || dmr.snapshot.lastError" class="dmr-error">
      {{ localError || dmr.actionError || dmr.snapshot.lastError }}
    </div>

    <!-- 主体双栏 -->
    <div class="dmr-grid">
      <!-- 左栏：双时隙卡片 + 常用 TG 列表 / 手工输入 -->
      <div class="dmr-col">
        <div class="dmr-slot-row">
          <!-- TS1 卡片 -->
          <article
            class="card dmr-slot-card ts1"
            :class="{ active: activeSlot === 1, rxing: !!dmr.snapshot.activeSlot1 }"
            @click="dmr.selectSlot(1)"
          >
            <div class="dmr-slot-head">
              <span class="dmr-ts-badge ts1">TS1</span>
              <span v-if="activeSlot === 1" class="dmr-active-tag">{{ zh ? "发射时隙" : "TX SLOT" }}</span>
            </div>
            <div class="dmr-tg-display">
              <strong>TG {{ dmr.snapshot.config.slot1Talkgroup }}</strong>
              <span v-if="slot1Name">{{ slot1Name }}</span>
            </div>
            <div class="dmr-slot-caller">
              <template v-if="dmr.snapshot.activeSlot1">
                <strong class="ok">{{ dmr.snapshot.activeSlot1.speaker }}</strong>
                <small>
                  TG{{ dmr.snapshot.activeSlot1.talkgroupId }}
                  <template v-if="dmr.snapshot.activeSlot1.location"> · {{ dmr.snapshot.activeSlot1.location }}</template>
                </small>
              </template>
              <span v-else class="dim">{{ zh ? "空闲" : "Idle" }}</span>
            </div>
            <div class="dmr-meter-track">
              <div class="dmr-meter-fill ts1" :style="{ width: Math.min(100, dmr.rxLevelSlot1 * 100) + '%' }"></div>
            </div>
          </article>

          <!-- TS2 卡片 -->
          <article
            class="card dmr-slot-card ts2"
            :class="{ active: activeSlot === 2, rxing: !!dmr.snapshot.activeSlot2 }"
            @click="dmr.selectSlot(2)"
          >
            <div class="dmr-slot-head">
              <span class="dmr-ts-badge ts2">TS2</span>
              <span v-if="activeSlot === 2" class="dmr-active-tag">{{ zh ? "发射时隙" : "TX SLOT" }}</span>
            </div>
            <div class="dmr-tg-display">
              <strong>TG {{ dmr.snapshot.config.slot2Talkgroup }}</strong>
              <span v-if="slot2Name">{{ slot2Name }}</span>
            </div>
            <div class="dmr-slot-caller">
              <template v-if="dmr.snapshot.activeSlot2">
                <strong class="ok">{{ dmr.snapshot.activeSlot2.speaker }}</strong>
                <small>
                  TG{{ dmr.snapshot.activeSlot2.talkgroupId }}
                  <template v-if="dmr.snapshot.activeSlot2.location"> · {{ dmr.snapshot.activeSlot2.location }}</template>
                </small>
              </template>
              <span v-else class="dim">{{ zh ? "空闲" : "Idle" }}</span>
            </div>
            <div class="dmr-meter-track">
              <div class="dmr-meter-fill ts2" :style="{ width: Math.min(100, dmr.rxLevelSlot2 * 100) + '%' }"></div>
            </div>
          </article>
        </div>

        <!-- 常用 Talk Group 与切换 -->
        <article class="card dmr-card">
          <div class="dmr-card-head">
            <span class="dmr-sublabel">
              {{ zh ? `常用 Talk Group（点击切入 TS${activeSlot}）` : `Favorite Talkgroups (TS${activeSlot})` }}
            </span>
            <button class="ghost-btn compact-ghost" @click="openAddFav">
              + {{ zh ? "新增" : "Add" }}
            </button>
          </div>

          <input
            v-if="dmr.snapshot.config.favoriteTalkgroups.length > 5"
            v-model="tgSearch"
            type="text"
            class="dmr-input"
            :placeholder="zh ? '搜索 TG ID 或名称' : 'Search TG ID or name'"
          />

          <div class="dmr-tg-list">
            <div
              v-for="tg in filteredFavorites"
              :key="tg.id"
              class="dmr-tg-item"
              :class="{ active: activeTgId === tg.id }"
              @click="pickFavorite(tg)"
            >
              <div class="dmr-tg-item-info">
                <strong>{{ tg.name ? `${tg.name}（TG${tg.id}）` : `TG${tg.id}` }}</strong>
                <div class="dmr-tg-tags">
                  <span v-if="dmr.snapshot.config.slot1Talkgroup === tg.id" class="dmr-mini-tag ts1">TS1</span>
                  <span v-if="dmr.snapshot.config.slot2Talkgroup === tg.id" class="dmr-mini-tag ts2">TS2</span>
                </div>
              </div>
              <div class="dmr-tg-item-actions" @click.stop>
                <button class="ghost-btn compact-ghost" @click="openEditFav(tg)">{{ zh ? "编辑" : "Edit" }}</button>
                <button class="ghost-btn compact-ghost" @click="deleteFav(tg.id)">×</button>
              </div>
            </div>
            <div v-if="!filteredFavorites.length" class="dmr-empty">
              {{ zh ? "暂无匹配的常用 TG" : "No matching talkgroups" }}
            </div>
          </div>

          <div class="dmr-manual-tg">
            <input
              v-model="manualTgId"
              type="text"
              inputmode="numeric"
              class="dmr-input mono"
              :placeholder="zh ? `手工输入 TS${activeSlot} TG ID` : `Enter TS${activeSlot} TG ID`"
              @keydown.enter.prevent="applyManualTg"
            />
            <button class="primary-btn compact" @click="applyManualTg">
              {{ zh ? `应用到 TS${activeSlot}` : `Set TS${activeSlot}` }}
            </button>
          </div>
          <label class="dmr-check-row">
            <input v-model="manualSaveFav" type="checkbox" />
            <span>{{ zh ? "同时保存到常用 TG 组" : "Save to favorites" }}</span>
            <input
              v-if="manualSaveFav"
              v-model="manualTgName"
              type="text"
              class="dmr-input dmr-name-inline"
              :placeholder="zh ? '名称（可选）' : 'Name (optional)'"
            />
          </label>
        </article>
      </div>

      <!-- 右栏：通话记录 & 协议日志 -->
      <div class="dmr-col">
        <article class="card dmr-card dmr-history-card">
          <div class="dmr-card-head">
            <div class="dmr-tabs">
              <button :class="{ active: historyTab === 'calls' }" @click="historyTab = 'calls'">
                {{ zh ? "最近通话" : "Recent Calls" }} ({{ dmr.snapshot.recentCalls.length }})
              </button>
              <button :class="{ active: historyTab === 'logs' }" @click="historyTab = 'logs'">
                {{ zh ? "协议日志" : "Logs" }} ({{ dmr.snapshot.logs.length }})
              </button>
            </div>
            <span class="dmr-radioid-chip" @click="showSettings = true">
              RadioID: {{ dmr.snapshot.radioIdCount }}
            </span>
          </div>

          <div v-if="historyTab === 'calls'" class="dmr-scroll-list">
            <div v-if="!dmr.snapshot.recentCalls.length" class="dmr-empty">
              {{ zh ? "暂无 DMR 通话记录" : "No DMR calls yet" }}
            </div>
            <div v-for="call in dmr.snapshot.recentCalls" :key="call.id" class="dmr-call-row">
              <span class="dmr-mini-tag" :class="call.slot === 1 ? 'ts1' : 'ts2'">TS{{ call.slot }}</span>
              <span class="dmr-dir-tag" :class="call.direction">{{ call.direction.toUpperCase() }}</span>
              <div class="dmr-call-main">
                <strong>{{ call.speaker }}</strong>
                <small>
                  TG{{ call.talkgroupId }}
                  <template v-if="call.talkgroupName"> · {{ call.talkgroupName }}</template>
                  · ID {{ call.sourceId }}
                </small>
              </div>
              <div class="dmr-call-meta">
                <span>{{ formatDuration(call.durationMs) }}</span>
                <small>{{ call.time }}</small>
              </div>
            </div>
          </div>

          <div v-else class="dmr-scroll-list mono-list">
            <div v-if="!dmr.snapshot.logs.length" class="dmr-empty">
              {{ zh ? "暂无日志" : "No logs yet" }}
            </div>
            <div v-for="(entry, idx) in dmr.snapshot.logs" :key="idx" class="dmr-log-row" :data-level="entry.level">
              <span class="dmr-log-time">{{ entry.time }}</span>
              <strong class="dmr-log-lvl">[{{ entry.level.toUpperCase() }}]</strong>
              <span>{{ entry.message }}</span>
            </div>
          </div>
        </article>
      </div>
    </div>

    <!-- 底部 PTT 发射栏 -->
    <footer class="card dmr-ptt-bar">
      <div class="dmr-ptt-info">
        <strong :class="{ tx: isTransmitting }">
          {{
            isTransmitting
              ? zh ? `正在发射 (TS${activeSlot} · TG${activeTgId})` : `Transmitting (TS${activeSlot} · TG${activeTgId})`
              : isConnected
                ? zh ? `就绪 · TS${activeSlot} · TG${activeTgId}${activeTgName ? ` (${activeTgName})` : ""}` : `Ready · TS${activeSlot} · TG${activeTgId}`
                : zh ? "请先连接 DMR 服务器" : "Connect to DMR server first"
          }}
        </strong>
        <div class="dmr-tx-meter">
          <div class="dmr-meter-track">
            <div class="dmr-meter-fill tx" :style="{ width: Math.min(100, dmr.txLevel * 100) + '%' }"></div>
          </div>
          <small>{{ zh ? `快捷键：${pttKeyLabel}` : `Hotkey: ${pttKeyLabel}` }}</small>
        </div>
      </div>

      <button
        class="dmr-ptt-btn"
        :class="{ 'is-tx': isTransmitting }"
        :disabled="!isConnected"
        @mousedown.prevent="handlePttDown"
        @mouseup.prevent="handlePttUp"
        @mouseleave="handlePttUp"
        @touchstart.prevent="handlePttDown"
        @touchend.prevent="handlePttUp"
      >
        {{
          pttLocked && isTransmitting
            ? zh ? "锁定发射中" : "TX Locked"
            : isTransmitting
              ? zh ? "松开结束发射" : "Release to Stop"
              : zh ? "按住发射 PTT" : "Hold to Transmit (PTT)"
        }}
      </button>

      <button
        class="ghost-btn compact-ghost"
        :class="{ 'status-connected': pttLocked }"
        :disabled="!isConnected"
        @click="togglePttLock"
      >
        {{ pttLocked ? (zh ? "解锁" : "Unlock") : (zh ? "锁定" : "Lock") }}
      </button>
    </footer>

    <!-- 编辑常用 TG 弹窗 -->
    <div v-if="showFavEditor" class="dmr-modal-mask" @click.self="showFavEditor = false">
      <div class="card dmr-modal">
        <div class="dmr-card-head">
          <strong>{{ editingFavOldId !== null ? (zh ? "编辑常用 TG" : "Edit Favorite TG") : (zh ? "新增常用 TG" : "Add Favorite TG") }}</strong>
          <button class="ghost-btn compact-ghost" @click="showFavEditor = false">×</button>
        </div>
        <label class="dmr-field">
          <span>TG ID (1–16777215)</span>
          <input v-model="favIdInput" type="text" inputmode="numeric" class="dmr-input mono" />
        </label>
        <label class="dmr-field">
          <span>{{ zh ? "名称（可选）" : "Name (optional)" }}</span>
          <input v-model="favNameInput" type="text" class="dmr-input" :placeholder="zh ? '例如：全国中文' : 'e.g. China Main'" />
        </label>
        <div class="dmr-modal-actions">
          <button class="ghost-btn compact-ghost" @click="showFavEditor = false">{{ zh ? "取消" : "Cancel" }}</button>
          <button class="primary-btn compact" @click="saveFavEditor">{{ zh ? "保存" : "Save" }}</button>
        </div>
      </div>
    </div>

    <!-- DMR 参数设置弹窗 -->
    <div v-if="showSettings" class="dmr-modal-mask" @click.self="showSettings = false">
      <div class="card dmr-modal dmr-modal-wide">
        <div class="dmr-card-head">
          <strong>{{ zh ? "DMR 网络与热点参数" : "DMR Network & Hotspot Settings" }}</strong>
          <button class="ghost-btn compact-ghost" @click="showSettings = false">×</button>
        </div>

        <div class="dmr-preset-chips">
          <button
            v-for="p in dmr.presets"
            :key="p.id"
            class="dmr-chip"
            :class="{ active: draft.networkType === p.id }"
            @click="selectNetworkPreset(p.id)"
          >
            {{ p.displayName }}
          </button>
        </div>
        <small v-if="activePreset" class="dmr-hint">{{ activePreset.hint }}</small>

        <div class="dmr-form-grid">
          <label class="dmr-field">
            <span>{{ zh ? "呼号" : "Callsign" }}</span>
            <input v-model="draft.callsign" type="text" class="dmr-input mono" />
          </label>
          <label class="dmr-field">
            <span>DMR ID (7 位数字)</span>
            <input v-model.number="draft.dmrId" type="number" min="0" max="16777215" class="dmr-input mono" />
          </label>
          <label class="dmr-field">
            <span>ESSID (0–100) · {{ computedDraftEssid }}</span>
            <input v-model.number="draft.essid" type="number" min="0" max="100" class="dmr-input mono" />
          </label>
          <label class="dmr-field">
            <span>{{ zh ? "热点密码" : "Password" }}</span>
            <input v-model="draft.password" type="password" class="dmr-input" />
          </label>
          <label class="dmr-field">
            <span>{{ zh ? "服务器地址" : "Server Host" }}</span>
            <input v-model="draft.server" type="text" class="dmr-input mono" />
          </label>
          <label class="dmr-field">
            <span>{{ zh ? "端口" : "Port" }}</span>
            <input v-model.number="draft.port" type="number" min="1" max="65535" class="dmr-input mono" />
          </label>
          <label class="dmr-field">
            <span>{{ zh ? "色码 (CC 0–15)" : "Color Code (0–15)" }}</span>
            <input v-model.number="draft.colorCode" type="number" min="0" max="15" class="dmr-input mono" />
          </label>
          <label v-if="draft.networkType === 'xlx'" class="dmr-field">
            <span>{{ zh ? "XLX 模块 (A–Z)" : "XLX Module (A–Z)" }}</span>
            <input v-model="draft.module" type="text" maxlength="1" class="dmr-input mono" />
          </label>
          <label class="dmr-field dmr-span-2">
            <span>{{ zh ? "BrandMeister / RPTO 选项（可选）" : "BM / RPTO Options (optional)" }}</span>
            <input v-model="draft.bmOptions" type="text" class="dmr-input mono" placeholder="TS2=46001" />
          </label>
        </div>

        <div class="dmr-radioid-box">
          <div class="dmr-card-head">
            <span class="dmr-sublabel">RadioID {{ zh ? "呼号数据库" : "Database" }}</span>
            <small class="dmr-hint">{{ dmr.snapshot.radioIdCount }} {{ zh ? "条" : "records" }} · {{ radioIdUpdatedText }}</small>
          </div>
          <div class="dmr-manual-tg">
            <input v-model="draft.radioIdSourceUrl" type="text" class="dmr-input mono" />
            <button class="ghost-btn compact-ghost" :disabled="dmr.radioIdBusy" @click="runRadioIdUpdate">
              {{ dmr.radioIdBusy ? (zh ? "更新中..." : "Updating...") : (zh ? "立即更新" : "Update") }}
            </button>
          </div>
        </div>

        <div class="dmr-modal-actions">
          <button class="ghost-btn compact-ghost" @click="showSettings = false">{{ zh ? "取消" : "Cancel" }}</button>
          <button class="primary-btn compact" :disabled="dmr.busy" @click="saveSettings">{{ zh ? "保存配置" : "Save" }}</button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.dmr-shell {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 2px 0 10px;
}
.dmr-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
}
.dmr-title-group {
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
}
.dmr-brand-badge {
  width: 40px;
  height: 36px;
  border-radius: 10px;
  background: linear-gradient(135deg, #0284c7, #0d9488);
  color: #fff;
  display: grid;
  place-items: center;
  font-weight: 800;
  font-size: 12px;
  letter-spacing: 0.04em;
}
.dmr-title-row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.dmr-status-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  opacity: 0.82;
  margin-top: 2px;
}
.dmr-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: #64748b;
}
.dmr-dot[data-state="connected"] {
  background: #22c55e;
  box-shadow: 0 0 8px rgba(34, 197, 94, 0.7);
}
.dmr-dot[data-state="connecting"],
.dmr-dot[data-state="authenticating"],
.dmr-dot[data-state="configuring"],
.dmr-dot[data-state="reconnecting"] {
  background: #f59e0b;
}
.dmr-dot[data-state="error"] {
  background: #ef4444;
}
.dmr-pill {
  font-size: 11px;
  padding: 1px 7px;
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.16);
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.dmr-header-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.dmr-btn-disconnect {
  background: #dc2626 !important;
  border-color: #ef4444 !important;
}
.dmr-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
  border-radius: 12px;
  background: rgba(245, 158, 11, 0.14);
  border: 1px solid rgba(245, 158, 11, 0.38);
  font-size: 12px;
}
.dmr-banner div {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.dmr-error {
  padding: 8px 12px;
  border-radius: 10px;
  background: rgba(239, 68, 68, 0.14);
  border: 1px solid rgba(239, 68, 68, 0.4);
  color: #fca5a5;
  font-size: 12px;
}
.dmr-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.05fr) minmax(0, 0.95fr);
  gap: 10px;
}
@media (max-width: 960px) {
  .dmr-grid {
    grid-template-columns: 1fr;
  }
}
.dmr-col {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.dmr-slot-row {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.dmr-slot-card {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  cursor: pointer;
  border: 1px solid rgba(148, 163, 184, 0.16);
  transition: border-color 0.15s, box-shadow 0.15s;
}
.dmr-slot-card.ts1.active {
  border-color: rgba(56, 189, 248, 0.7);
  box-shadow: 0 0 0 1px rgba(56, 189, 248, 0.35);
}
.dmr-slot-card.ts2.active {
  border-color: rgba(20, 184, 166, 0.7);
  box-shadow: 0 0 0 1px rgba(20, 184, 166, 0.35);
}
.dmr-slot-card.rxing {
  background: rgba(34, 197, 94, 0.08);
}
.dmr-slot-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.dmr-ts-badge {
  font-size: 11px;
  font-weight: 800;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  color: #fff;
  padding: 2px 8px;
  border-radius: 6px;
}
.dmr-ts-badge.ts1 { background: #0284c7; }
.dmr-ts-badge.ts2 { background: #0d9488; }
.dmr-active-tag {
  font-size: 10px;
  font-weight: 700;
  opacity: 0.85;
}
.dmr-tg-display {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.dmr-tg-display strong {
  font-size: 20px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.dmr-tg-display span {
  font-size: 12px;
  opacity: 0.75;
}
.dmr-slot-caller {
  min-height: 32px;
  display: flex;
  flex-direction: column;
  font-size: 12px;
}
.dmr-slot-caller .ok {
  color: #4ade80;
}
.dmr-slot-caller .dim {
  opacity: 0.45;
}
.dmr-meter-track {
  height: 5px;
  border-radius: 999px;
  background: rgba(15, 23, 42, 0.65);
  overflow: hidden;
}
.dmr-meter-fill {
  height: 100%;
  transition: width 0.08s linear;
}
.dmr-meter-fill.ts1 { background: #38bdf8; }
.dmr-meter-fill.ts2 { background: #2dd4bf; }
.dmr-meter-fill.tx { background: #f87171; }
.dmr-card {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.dmr-history-card {
  min-height: 380px;
}
.dmr-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.dmr-sublabel {
  font-size: 12px;
  font-weight: 600;
  opacity: 0.85;
}
.dmr-input {
  width: 100%;
  padding: 6px 10px;
  border-radius: 8px;
  border: 1px solid rgba(148, 163, 184, 0.25);
  background: rgba(15, 23, 42, 0.55);
  color: inherit;
  font-size: 13px;
}
.dmr-tg-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 210px;
  overflow-y: auto;
}
.dmr-tg-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 10px;
  border-radius: 9px;
  background: rgba(15, 23, 42, 0.36);
  border: 1px solid transparent;
  cursor: pointer;
}
.dmr-tg-item.active {
  border-color: rgba(56, 189, 248, 0.65);
  background: rgba(2, 132, 199, 0.16);
}
.dmr-tg-item-info {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.dmr-tg-item-info strong {
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.dmr-tg-tags {
  display: flex;
  gap: 4px;
}
.dmr-tg-item-actions {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}
.dmr-mini-tag {
  font-size: 10px;
  font-weight: 700;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  padding: 1px 5px;
  border-radius: 5px;
}
.dmr-mini-tag.ts1 {
  background: rgba(56, 189, 248, 0.18);
  color: #38bdf8;
}
.dmr-mini-tag.ts2 {
  background: rgba(45, 212, 191, 0.18);
  color: #2dd4bf;
}
.dmr-dir-tag {
  font-size: 10px;
  font-weight: 700;
  padding: 1px 5px;
  border-radius: 5px;
}
.dmr-dir-tag.rx {
  background: rgba(34, 197, 94, 0.16);
  color: #4ade80;
}
.dmr-dir-tag.tx {
  background: rgba(239, 68, 68, 0.18);
  color: #f87171;
}
.dmr-manual-tg {
  display: flex;
  gap: 8px;
  align-items: center;
}
.dmr-check-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  flex-wrap: wrap;
}
.dmr-name-inline {
  width: 150px;
}
.dmr-tabs {
  display: flex;
  gap: 4px;
}
.dmr-tabs button {
  padding: 4px 10px;
  border-radius: 7px;
  border: 1px solid rgba(148, 163, 184, 0.2);
  background: transparent;
  color: inherit;
  font-size: 12px;
  cursor: pointer;
}
.dmr-tabs button.active {
  background: rgba(56, 189, 248, 0.18);
  border-color: rgba(56, 189, 248, 0.6);
  color: #38bdf8;
}
.dmr-radioid-chip {
  font-size: 11px;
  opacity: 0.72;
  cursor: pointer;
}
.dmr-scroll-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
  max-height: 360px;
  overflow-y: auto;
}
.dmr-call-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 9px;
  border-radius: 8px;
  background: rgba(15, 23, 42, 0.35);
}
.dmr-call-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.dmr-call-main strong {
  font-size: 13px;
}
.dmr-call-main small {
  font-size: 11px;
  opacity: 0.68;
}
.dmr-call-meta {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  font-size: 11px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.dmr-call-meta small {
  opacity: 0.6;
}
.dmr-log-row {
  display: flex;
  gap: 6px;
  font-size: 11px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  line-height: 1.45;
  padding: 2px 4px;
}
.dmr-log-row[data-level="error"] { color: #fca5a5; }
.dmr-log-row[data-level="warn"] { color: #fcd34d; }
.dmr-log-time { opacity: 0.5; flex-shrink: 0; }
.dmr-log-lvl { flex-shrink: 0; }
.dmr-empty {
  text-align: center;
  opacity: 0.5;
  font-size: 12px;
  padding: 18px 0;
}
.dmr-ptt-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 14px;
}
.dmr-ptt-info {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.dmr-ptt-info strong.tx {
  color: #f87171;
}
.dmr-tx-meter {
  display: flex;
  align-items: center;
  gap: 8px;
}
.dmr-tx-meter .dmr-meter-track {
  flex: 1;
  max-width: 240px;
}
.dmr-tx-meter small {
  opacity: 0.65;
  font-size: 11px;
}
.dmr-ptt-btn {
  padding: 10px 26px;
  border-radius: 10px;
  border: 1px solid rgba(56, 189, 248, 0.45);
  background: linear-gradient(135deg, #0284c7, #0d9488);
  color: #fff;
  font-weight: 700;
  font-size: 14px;
  cursor: pointer;
}
.dmr-ptt-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.dmr-ptt-btn.is-tx {
  background: linear-gradient(135deg, #dc2626, #b91c1c);
  border-color: #f87171;
  box-shadow: 0 0 18px rgba(239, 68, 68, 0.5);
}
.dmr-modal-mask {
  position: fixed;
  inset: 0;
  background: rgba(2, 6, 23, 0.68);
  display: grid;
  place-items: center;
  z-index: 60;
  padding: 16px;
}
.dmr-modal {
  width: min(440px, 100%);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.dmr-modal-wide {
  width: min(640px, 100%);
  max-height: 90vh;
  overflow-y: auto;
}
.dmr-preset-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.dmr-chip {
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid rgba(148, 163, 184, 0.25);
  background: transparent;
  color: inherit;
  font-size: 12px;
  cursor: pointer;
}
.dmr-chip.active {
  background: rgba(56, 189, 248, 0.2);
  border-color: rgba(56, 189, 248, 0.7);
  color: #38bdf8;
}
.dmr-hint {
  font-size: 11px;
  opacity: 0.7;
}
.dmr-form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.dmr-span-2 {
  grid-column: span 2;
}
.dmr-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
}
.dmr-radioid-box {
  padding: 10px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.4);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.dmr-modal-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
