import {
  CIV_CMD_ACK,
  CIV_CMD_NAK,
  CIV_PREAMBLE,
  CIV_TERMINATOR,
  CivFrameParser,
  civLevelToPercent,
  decodeFrequencyBcd,
  decodeLevelBcd,
  encodeFrame,
  encodeFrequencyBcd,
  encodeLevelBcd,
  formatSMeter,
  parseHexBytes,
  percentToCivLevel,
  toHexString,
  type CivFrame,
} from "./civCodec";
import {
  createInitialRigState,
  formatHexByte,
  RigMeterMath,
  type RigProfile,
  type RigSliderKind,
  type RigState,
  type RigToggleKind,
  type RigUserConfig,
} from "./models";

interface QueuedCommand {
  bytes: number[];
  cmd: number;
  subCmd: number | null;
  retries: number;
  isPoll: boolean;
  label: string;
  coalesceFreq?: boolean;
}

interface PendingWait {
  cmd: number;
  subCmd: number | null;
  resolve: (frame: CivFrame | null) => void;
}

const MAX_SERIAL_LOGS = 80;
const MAX_RECENT_TX = 16;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function sliderSubCmd(kind: RigSliderKind): number | null {
  switch (kind) {
    case "AF_GAIN": return 0x01;
    case "RF_GAIN": return 0x02;
    case "SQL": return 0x03;
    case "NR_LEVEL": return 0x06;
    case "RF_POWER": return 0x0a;
    case "MIC_GAIN": return 0x0b;
  }
}

export class IcomCivDriver {
  private readonly parser = new CivFrameParser();
  private readonly recentTxBodies: number[][] = [];
  private readonly queue: QueuedCommand[] = [];
  private attached = false;
  private workerRunning = false;
  private pollTimer: ReturnType<typeof setInterval> | null = null;
  private pendingWait: PendingWait | null = null;
  private voiceTxActive = false;
  private latestDesiredFreqHz: number | null = null;
  private pendingFreqQueued = false;
  private lastUserFreqSetAtMs = 0;
  private state: RigState;

  constructor(
    private readonly profile: RigProfile,
    private readonly config: RigUserConfig,
    private readonly sendBytes: (bytes: number[]) => Promise<void> | void,
    private readonly onStateChange: (next: RigState) => void,
    private readonly pacingMs = 45,
    private readonly responseTimeoutMs = 450,
  ) {
    this.state = createInitialRigState(profile);
    this.onStateChange({ ...this.state });
  }

  private get rigAddr(): number {
    return this.config.civAddress & 0xff;
  }

  private get ctrlAddr(): number {
    return this.config.controllerAddress & 0xff;
  }

  private get hasTxMeters(): boolean {
    return this.profile.capabilities.meters.some((m) => m === "POWER" || m === "SWR" || m === "ALC");
  }

  private canUseSoftPtt(): boolean {
    return this.profile.capabilities.supportsSoftPtt && this.config.pttPolicy === "CIV_AND_NRL";
  }

  private patch(partial: Partial<RigState>): void {
    this.state = { ...this.state, ...partial };
    this.onStateChange(this.state);
  }

  private appendLog(direction: "TX" | "RX" | "SYS", text: string): void {
    const entry = { timestampMs: Date.now(), direction, text };
    const serialLogs = [...this.state.serialLogs, entry].slice(-MAX_SERIAL_LOGS);
    this.patch({ serialLogs });
  }

  attach(): void {
    if (this.attached) return;
    this.attached = true;
    this.parser.reset();
    this.recentTxBodies.length = 0;
    this.patch({ connection: "CONNECTING", lastError: null });
    this.appendLog(
      "SYS",
      `启动 ${this.profile.modelName} CI-V (地址 ${formatHexByte(this.rigAddr)} / 控制器 ${formatHexByte(this.ctrlAddr)})`,
    );
    this.startPolling();
    this.syncNow();
  }

  detach(): void {
    if (!this.attached) return;
    this.attached = false;
    if (this.state.isTransmitting && this.canUseSoftPtt()) {
      void this.sendImmediate(encodeFrame(this.rigAddr, this.ctrlAddr, 0x1c, [0x00, 0x00]));
    }
    if (this.pollTimer) {
      clearInterval(this.pollTimer);
      this.pollTimer = null;
    }
    this.queue.length = 0;
    this.latestDesiredFreqHz = null;
    this.pendingFreqQueued = false;
    this.lastUserFreqSetAtMs = 0;
    if (this.pendingWait) {
      const wait = this.pendingWait;
      this.pendingWait = null;
      wait.resolve(null);
    }
    this.patch({ connection: "DETACHED", isTransmitting: false, tuningActive: false });
  }

  close(): void {
    this.detach();
  }

  syncNow(): void {
    if (!this.attached) return;
    const caps = this.profile.capabilities;
    this.enqueue(0x19, [0x00], 0, false, "读取ID");
    this.enqueue(0x03, [], 0, false, "读取频率");
    this.enqueue(0x04, [], 0, false, "读取模式");
    this.enqueue(0x15, [0x02], 0, false, "读取S表");
    if (caps.supportsSqlStatus) this.enqueue(0x15, [0x01], 0, false, "读取静噪");
    if (caps.supportsDualVfoRead) {
      this.enqueue(0x25, [0x00], 0, false, "读取VFO A");
      this.enqueue(0x25, [0x01], 0, false, "读取VFO B");
    }
    if (caps.toggles.includes("ATT")) this.enqueue(0x11, [], 0, false, "读取ATT");
    if (caps.toggles.includes("PREAMP")) this.enqueue(0x16, [0x02], 0, false, "读取PRE");
    if (caps.toggles.includes("AGC")) this.enqueue(0x16, [0x12], 0, false, "读取AGC");
    if (caps.toggles.includes("NB")) this.enqueue(0x16, [0x22], 0, false, "读取NB");
    if (caps.toggles.includes("NR")) this.enqueue(0x16, [0x40], 0, false, "读取NR");
    if (caps.toggles.includes("ANF")) this.enqueue(0x16, [0x41], 0, false, "读取ANF");
    if (caps.toggles.includes("COMP")) this.enqueue(0x16, [0x44], 0, false, "读取COMP");
    if (caps.toggles.includes("VOX")) this.enqueue(0x16, [0x46], 0, false, "读取VOX");
    if (caps.toggles.includes("BK_IN")) this.enqueue(0x16, [0x47], 0, false, "读取BK-IN");
    if (caps.supportsDataMode) this.enqueue(0x1a, [0x06], 0, false, "读取DATA");
    if (caps.supportsTuner) this.enqueue(0x1c, [0x01], 0, false, "读取ATU");
    for (const slider of caps.sliders) {
      const sub = sliderSubCmd(slider);
      if (sub !== null) this.enqueue(0x14, [sub], 0, false, `读取${slider}`);
    }
  }

  setFrequency(hz: number): void {
    const clamped = Math.max(this.profile.frequencyMinHz, Math.min(this.profile.frequencyMaxHz, Math.round(hz)));
    this.patch({ frequencyHz: clamped });
    this.latestDesiredFreqHz = clamped;
    this.lastUserFreqSetAtMs = Date.now();
    if (!this.pendingFreqQueued) {
      this.pendingFreqQueued = true;
      const queued = this.enqueue(0x05, encodeFrequencyBcd(clamped, 5), 1, false, `设频率 ${clamped}`, true);
      if (!queued) {
        this.pendingFreqQueued = false;
      }
    }
  }

  setMode(mode: string, filterIndex?: number): void {
    const spec = this.profile.modes.find((m) => m.name.toLowerCase() === mode.toLowerCase());
    if (!spec || spec.civCode < 0) return;
    const fil = Math.max(1, Math.min(3, filterIndex ?? this.state.filterIndex));
    this.patch({ mode: spec.name, filterIndex: fil });
    const data = this.profile.capabilities.supportsFilterSelect ? [spec.civCode, fil] : [spec.civCode];
    this.enqueue(0x06, data, 1, false, `设模式 ${spec.name}`);
  }

  selectVfo(vfo: "A" | "B"): void {
    if (!this.profile.capabilities.supportsVfoControl) return;
    const sub = vfo === "B" ? 0x01 : 0x00;
    this.latestDesiredFreqHz = null;
    this.patch({ activeVfo: vfo });
    this.enqueue(0x07, [sub], 1, false, `VFO ${vfo}`);
    this.enqueue(0x03);
    this.enqueue(0x04);
  }

  swapVfo(): void {
    if (!this.profile.capabilities.supportsVfoControl) return;
    this.latestDesiredFreqHz = null;
    this.patch({
      frequencyHz: this.state.vfoBHz,
      vfoBHz: this.state.frequencyHz,
      mode: this.state.vfoBMode,
      vfoBMode: this.state.mode,
    });
    this.enqueue(0x07, [0xb0], 1, false, "A/B 切换");
    this.enqueue(0x03);
    this.enqueue(0x04);
  }

  equalizeVfo(): void {
    if (!this.profile.capabilities.supportsVfoControl) return;
    this.patch({ vfoBHz: this.state.frequencyHz, vfoBMode: this.state.mode });
    this.enqueue(0x07, [0xa0], 1, false, "A=B");
  }

  setSplit(on: boolean): void {
    if (!this.profile.capabilities.supportsSplit) return;
    this.patch({ splitOn: on });
    this.enqueue(0x0f, [on ? 0x01 : 0x00], 1, false, `SPLIT ${on ? "ON" : "OFF"}`);
  }

  setToggle(kind: RigToggleKind, value: number): void {
    if (!this.profile.capabilities.toggles.includes(kind)) return;
    const v = value & 0xff;
    switch (kind) {
      case "PREAMP":
        this.patch({ preampCode: v });
        this.enqueue(0x16, [0x02, v], 1, false, `PRE=${v}`);
        break;
      case "ATT":
        this.patch({ attCode: v });
        this.enqueue(0x11, [v], 1, false, `ATT=${v}`);
        break;
      case "AGC":
        this.patch({ agcCode: v });
        this.enqueue(0x16, [0x12, v], 1, false, `AGC=${v}`);
        break;
      case "NB":
        this.patch({ nbOn: v !== 0 });
        this.enqueue(0x16, [0x22, v !== 0 ? 1 : 0], 1, false, "NB");
        break;
      case "NR":
        this.patch({ nrOn: v !== 0 });
        this.enqueue(0x16, [0x40, v !== 0 ? 1 : 0], 1, false, "NR");
        break;
      case "ANF":
        this.patch({ anfOn: v !== 0 });
        this.enqueue(0x16, [0x41, v !== 0 ? 1 : 0], 1, false, "ANF");
        break;
      case "COMP":
        this.patch({ compOn: v !== 0 });
        this.enqueue(0x16, [0x44, v !== 0 ? 1 : 0], 1, false, "COMP");
        break;
      case "VOX":
        this.patch({ voxOn: v !== 0 });
        this.enqueue(0x16, [0x46, v !== 0 ? 1 : 0], 1, false, "VOX");
        break;
      case "BK_IN":
        this.patch({ bkInOn: v !== 0 });
        this.enqueue(0x16, [0x47, v !== 0 ? 1 : 0], 1, false, "BK-IN");
        break;
      case "DATA":
        if (!this.profile.capabilities.supportsDataMode) return;
        this.patch({ dataMode: v !== 0 });
        this.enqueue(0x1a, [0x06, v !== 0 ? 1 : 0, v !== 0 ? this.state.filterIndex : 0], 1, false, "DATA");
        break;
      case "SPLIT":
        this.setSplit(v !== 0);
        break;
      case "TUNER":
        if (!this.profile.capabilities.supportsTuner) return;
        if (v === 2) {
          this.patch({ tunerOn: true, tuningActive: true });
          this.enqueue(0x1c, [0x01, 0x02], 0, false, "天调 TUNE");
        } else if (v === 1) {
          this.patch({ tunerOn: true });
          this.enqueue(0x1c, [0x01, 0x01], 1, false, "ATU ON");
        } else {
          this.patch({ tunerOn: false, tuningActive: false });
          this.enqueue(0x1c, [0x01, 0x00], 1, false, "ATU OFF");
        }
        break;
    }
  }

  setSlider(kind: RigSliderKind, percent: number): void {
    if (!this.profile.capabilities.sliders.includes(kind)) return;
    const pct = Math.max(0, Math.min(100, Math.round(percent)));
    const sub = sliderSubCmd(kind);
    if (sub === null) return;
    const bcd = encodeLevelBcd(percentToCivLevel(pct));
    if (kind === "RF_POWER") this.patch({ rfPowerPct: pct });
    else if (kind === "AF_GAIN") this.patch({ afGainPct: pct });
    else if (kind === "RF_GAIN") this.patch({ rfGainPct: pct });
    else if (kind === "SQL") this.patch({ sqlPct: pct });
    else if (kind === "MIC_GAIN") this.patch({ micGainPct: pct });
    else if (kind === "NR_LEVEL") this.patch({ nrLevelPct: pct });
    this.enqueue(0x14, [sub, bcd[0], bcd[1]], 1, false, `${kind}=${pct}%`);
  }

  setSoftPtt(on: boolean): void {
    if (!this.canUseSoftPtt()) {
      if (on) {
        const msg = !this.profile.capabilities.supportsSoftPtt
          ? `${this.profile.modelName} 不支持 CI-V 软 PTT，请走 NRL 硬件 PTT`
          : "当前设置为「仅 NRL 硬件 PTT」";
        this.appendLog("SYS", msg);
      }
      return;
    }
    this.patch({ isTransmitting: on });
    this.enqueue(0x1c, [0x00, on ? 0x01 : 0x00], 0, false, on ? "CI-V TX" : "CI-V RX");
  }

  setRigPower(on: boolean): void {
    if (!this.profile.capabilities.supportsPowerControl) {
      this.appendLog("SYS", `${this.profile.modelName} 不支持 CI-V 远程开关机`);
      return;
    }
    this.patch({ rigPowerOn: on });
    const preambles = on ? Math.min(150, Math.max(20, Math.floor(this.config.baudRate / 600))) : 2;
    const bytes = encodeFrame(this.rigAddr, this.ctrlAddr, 0x18, [on ? 0x01 : 0x00], preambles);
    this.queue.push({
      bytes,
      cmd: 0x18,
      subCmd: on ? 0x01 : 0x00,
      retries: 0,
      isPoll: false,
      label: on ? "远程开机" : "远程关机",
    });
    this.drainQueue();
  }

  setVoiceTransmitting(tx: boolean): void {
    this.voiceTxActive = tx;
    this.patch({ isVoiceTransmitting: tx });
    if (this.canUseSoftPtt()) {
      this.setSoftPtt(tx);
    }
  }

  sendRaw(input: string): void {
    const parsed = parseHexBytes(input);
    if (!parsed || parsed.length === 0) {
      this.appendLog("SYS", `HEX 格式无效: ${input}`);
      return;
    }
    const isFull =
      parsed.length >= 6 &&
      parsed[0] === CIV_PREAMBLE &&
      parsed[1] === CIV_PREAMBLE &&
      parsed[parsed.length - 1] === CIV_TERMINATOR;
    const frameBytes = isFull ? parsed : encodeFrame(this.rigAddr, this.ctrlAddr, parsed[0], parsed.slice(1));
    const firstNonFe = frameBytes.findIndex((b) => b !== CIV_PREAMBLE);
    const bodyCmd = firstNonFe >= 0 && firstNonFe + 2 < frameBytes.length ? frameBytes[firstNonFe + 2] : 0;
    this.queue.push({ bytes: frameBytes, cmd: bodyCmd, subCmd: null, retries: 0, isPoll: false, label: "手动HEX" });
    this.drainQueue();
  }

  onIncomingBytes(bytes: number[]): void {
    if (bytes.length === 0) return;
    this.patch({ rxBytesTotal: this.state.rxBytesTotal + bytes.length });
    const frames = this.parser.feed(bytes);
    for (const frame of frames) {
      if (this.isEcho(frame)) continue;
      this.appendLog("RX", toHexString(encodeFrame(frame.toAddr, frame.fromAddr, frame.cmd, frame.data)));
      this.handleFrame(frame);
    }
  }

  clearSerialLog(): void {
    this.patch({ serialLogs: [], txBytesTotal: 0, rxBytesTotal: 0 });
  }

  private enqueue(
    cmd: number,
    data: number[] = [],
    retries = 0,
    isPoll = false,
    label = "",
    coalesceFreq = false,
  ): boolean {
    if (!coalesceFreq && this.queue.length >= 64) return false;
    const bytes = encodeFrame(this.rigAddr, this.ctrlAddr, cmd, data);
    const subCmd = data.length > 0 ? data[0] & 0xff : null;
    this.queue.push({ bytes, cmd, subCmd, retries, isPoll, label, coalesceFreq });
    this.drainQueue();
    return true;
  }

  private startPolling(): void {
    if (this.pollTimer) clearInterval(this.pollTimer);
    if (this.config.pollIntervalMs <= 0) return;
    this.pollTimer = setInterval(() => {
      if (!this.attached) return;
      if (this.voiceTxActive || this.state.isTransmitting) {
        if (this.hasTxMeters) {
          if (this.profile.capabilities.meters.includes("POWER")) this.enqueue(0x15, [0x11], 0, true);
          if (this.profile.capabilities.meters.includes("SWR")) this.enqueue(0x15, [0x12], 0, true);
          if (this.profile.capabilities.meters.includes("ALC")) this.enqueue(0x15, [0x13], 0, true);
        }
      } else {
        this.enqueue(0x15, [0x02], 0, true);
        if (this.profile.capabilities.supportsSqlStatus) {
          this.enqueue(0x15, [0x01], 0, true);
        }
      }
    }, this.config.pollIntervalMs);
  }

  private async drainQueue(): Promise<void> {
    if (this.workerRunning) return;
    this.workerRunning = true;
    try {
      while (this.attached && this.queue.length > 0) {
        const item = this.queue.shift()!;
        let effective = item;
        if (item.coalesceFreq) {
          const targetHz = this.latestDesiredFreqHz;
          this.pendingFreqQueued = false;
          if (targetHz !== null) {
            effective = {
              ...item,
              bytes: encodeFrame(this.rigAddr, this.ctrlAddr, 0x05, encodeFrequencyBcd(targetHz, 5)),
              label: `设频率 ${targetHz}`,
            };
          }
        }
        await this.executeCommand(effective);
        if (this.pacingMs > 0) await sleep(this.pacingMs);
      }
    } finally {
      this.workerRunning = false;
    }
  }

  private async executeCommand(item: QueuedCommand): Promise<void> {
    let attempt = 0;
    while (attempt <= item.retries && this.attached) {
      const reply = await new Promise<CivFrame | null>((resolve) => {
        const timer = setTimeout(() => {
          if (this.pendingWait?.resolve === done) {
            this.pendingWait = null;
          }
          resolve(null);
        }, this.responseTimeoutMs);
        const done = (frame: CivFrame | null) => {
          clearTimeout(timer);
          resolve(frame);
        };
        this.pendingWait = { cmd: item.cmd, subCmd: item.subCmd, resolve: done };
        void this.sendImmediate(item.bytes).then((ok) => {
          if (!ok) {
            if (this.pendingWait?.resolve === done) this.pendingWait = null;
            done(null);
          }
        });
      });
      if (reply && reply.cmd !== CIV_CMD_NAK) return;
      attempt++;
      if (reply?.cmd === CIV_CMD_NAK && !item.isPoll) {
        this.appendLog("SYS", `电台返回 NAK (${item.label || formatHexByte(item.cmd)})`);
      }
    }
  }

  private async sendImmediate(bytes: number[]): Promise<boolean> {
    const start = bytes.findIndex((b) => b !== CIV_PREAMBLE);
    const end = bytes[bytes.length - 1] === CIV_TERMINATOR ? bytes.length - 1 : bytes.length;
    if (this.config.filterEcho && start >= 0 && end - start >= 3) {
      this.recentTxBodies.push(bytes.slice(start, end));
      while (this.recentTxBodies.length > MAX_RECENT_TX) this.recentTxBodies.shift();
    }
    this.appendLog("TX", toHexString(bytes));
    this.patch({ txBytesTotal: this.state.txBytesTotal + bytes.length });
    try {
      await this.sendBytes(bytes);
      return true;
    } catch (err) {
      if (this.state.connection === "CONNECTED") {
        this.patch({ lastError: `串口透传发送失败: ${String(err)}` });
      } else {
        this.appendLog("SYS", "NRL 未连接，当前为本地预览");
      }
      return false;
    }
  }

  private isEcho(frame: CivFrame): boolean {
    if (!this.config.filterEcho) return false;
    if (frame.toAddr !== this.rigAddr || frame.fromAddr !== this.ctrlAddr) return false;
    const body = [frame.toAddr, frame.fromAddr, frame.cmd, ...frame.data];
    const idx = this.recentTxBodies.findIndex(
      (tx) => tx.length === body.length && tx.every((v, i) => v === body[i]),
    );
    if (idx >= 0) {
      this.recentTxBodies.splice(idx, 1);
      return true;
    }
    return false;
  }

  private handleFrame(frame: CivFrame): void {
    if (frame.toAddr !== this.ctrlAddr && frame.toAddr !== 0x00) return;
    if (frame.fromAddr !== this.rigAddr && this.rigAddr !== 0x00) return;

    const wait = this.pendingWait;
    const isAckOrNak = frame.cmd === CIV_CMD_ACK || frame.cmd === CIV_CMD_NAK;
    if (wait && (isAckOrNak || frame.cmd === wait.cmd)) {
      if (isAckOrNak || wait.subCmd === null || frame.data.length === 0 || frame.data[0] === wait.subCmd) {
        this.pendingWait = null;
        wait.resolve(frame);
      }
    }

    if (this.state.connection !== "CONNECTED") {
      this.patch({ connection: "CONNECTED", lastError: null });
    }

    switch (frame.cmd) {
      case 0x00:
      case 0x03: {
        const hz = decodeFrequencyBcd(frame.data);
        if (hz !== null) {
          const desired = this.latestDesiredFreqHz;
          const ignoreStale =
            desired !== null &&
            hz !== desired &&
            Date.now() - this.lastUserFreqSetAtMs < 450;
          if (!ignoreStale) {
            this.patch({ frequencyHz: hz });
          }
        }
        break;
      }
      case 0x01:
      case 0x04: {
        if (frame.data.length > 0) {
          const code = frame.data[0];
          const found = this.profile.modes.find((m) => m.civCode === code);
          const fil = frame.data.length >= 2 ? Math.max(1, Math.min(3, frame.data[1])) : this.state.filterIndex;
          if (found) this.patch({ mode: found.name, filterIndex: fil });
        }
        break;
      }
      case 0x0f:
        if (frame.data.length > 0) this.patch({ splitOn: frame.data[0] !== 0 });
        break;
      case 0x11:
        if (frame.data.length > 0) this.patch({ attCode: frame.data[0] });
        break;
      case 0x14:
        this.handleLevel(frame.data);
        break;
      case 0x15:
        this.handleMeter(frame.data);
        break;
      case 0x16:
        this.handleToggle(frame.data);
        break;
      case 0x19:
        if (frame.data.length >= 2 && frame.data[0] === 0x00) {
          const id = frame.data[1];
          this.patch({ detectedRigId: id, lastEvent: `ID 0x${formatHexByte(id)}` });
        }
        break;
      case 0x1a:
        if (frame.data.length >= 2 && frame.data[0] === 0x06) {
          this.patch({ dataMode: frame.data[1] !== 0 });
        }
        break;
      case 0x1c:
        if (frame.data.length >= 2) {
          if (frame.data[0] === 0x00) this.patch({ isTransmitting: frame.data[1] !== 0 });
          else if (frame.data[0] === 0x01) {
            this.patch({ tunerOn: frame.data[1] !== 0, tuningActive: frame.data[1] === 2 });
          }
        }
        break;
      case 0x25:
        if (frame.data.length >= 6) {
          const sel = frame.data[0];
          const hz = decodeFrequencyBcd(frame.data.slice(1, 6));
          if (hz !== null) {
            this.patch(sel === 0x01 ? { vfoBHz: hz } : { frequencyHz: hz });
          }
        }
        break;
      case 0x26:
        if (frame.data.length >= 2) {
          const sel = frame.data[0];
          const found = this.profile.modes.find((m) => m.civCode === frame.data[1]);
          if (found) this.patch(sel === 0x01 ? { vfoBMode: found.name } : { mode: found.name });
        }
        break;
      case CIV_CMD_NAK:
        this.patch({ lastEvent: "NAK" });
        break;
      case CIV_CMD_ACK:
      default:
        break;
    }
  }

  private handleLevel(data: number[]): void {
    if (data.length < 3) return;
    const raw = decodeLevelBcd(data, 1);
    if (raw === null) return;
    const pct = civLevelToPercent(raw);
    switch (data[0]) {
      case 0x01: this.patch({ afGainPct: pct }); break;
      case 0x02: this.patch({ rfGainPct: pct }); break;
      case 0x03: this.patch({ sqlPct: pct }); break;
      case 0x06: this.patch({ nrLevelPct: pct }); break;
      case 0x0a: this.patch({ rfPowerPct: pct }); break;
      case 0x0b: this.patch({ micGainPct: pct }); break;
    }
  }

  private handleMeter(data: number[]): void {
    if (data.length < 2) return;
    const sub = data[0];
    if (sub === 0x01) {
      this.patch({ sqlOpen: data[1] !== 0 });
      return;
    }
    const raw = decodeLevelBcd(data, 1);
    if (raw === null) return;
    switch (sub) {
      case 0x02: {
        const clamped = Math.max(0, Math.min(255, raw));
        this.patch({ sMeterRaw: clamped, sMeterLabel: formatSMeter(clamped, this.profile.sMeterS9Raw) });
        break;
      }
      case 0x11: this.patch({ powerPct: civLevelToPercent(raw) }); break;
      case 0x12: this.patch({ swr: RigMeterMath.civRawToSwr(raw) }); break;
      case 0x13: this.patch({ alcPct: Math.min(100, Math.round((Math.min(120, raw) * 100) / 120)) }); break;
      case 0x14: this.patch({ compPct: civLevelToPercent(raw) }); break;
      case 0x15: this.patch({ vdRaw: raw }); break;
      case 0x16: this.patch({ idRaw: raw }); break;
    }
  }

  private handleToggle(data: number[]): void {
    if (data.length < 2) return;
    const val = data[1];
    switch (data[0]) {
      case 0x02: this.patch({ preampCode: val }); break;
      case 0x12: this.patch({ agcCode: val }); break;
      case 0x22: this.patch({ nbOn: val !== 0 }); break;
      case 0x40: this.patch({ nrOn: val !== 0 }); break;
      case 0x41: this.patch({ anfOn: val !== 0 }); break;
      case 0x44: this.patch({ compOn: val !== 0 }); break;
      case 0x46: this.patch({ voxOn: val !== 0 }); break;
      case 0x47: this.patch({ bkInOn: val !== 0 }); break;
    }
  }
}
