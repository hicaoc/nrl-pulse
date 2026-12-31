import {
  CIV_CMD_ACK,
  CIV_PREAMBLE,
  CIV_TERMINATOR,
  encodeFrame,
  encodeFrequencyBcd,
  encodeLevelBcd,
  formatSMeter,
  parseHexBytes,
  percentToCivLevel,
  toHexString,
} from "./civCodec";
import {
  createInitialRigState,
  type RigProfile,
  type RigSliderKind,
  type RigState,
  type RigToggleKind,
  type RigUserConfig,
} from "./models";

const SIM_TICK_MS = 250;
const MAX_SERIAL_LOGS = 80;
const CALLING_STATIONS = [
  1_840_000,
  3_850_000,
  7_050_000,
  7_055_000,
  7_080_000,
  10_136_000,
  14_074_000,
  14_270_000,
  18_130_000,
  21_270_000,
  24_950_000,
  28_400_000,
  50_150_000,
  145_000_000,
  435_000_000,
];

function sliderSubCmd(kind: RigSliderKind): number {
  switch (kind) {
    case "AF_GAIN": return 0x01;
    case "RF_GAIN": return 0x02;
    case "SQL": return 0x03;
    case "NR_LEVEL": return 0x06;
    case "RF_POWER": return 0x0a;
    case "MIC_GAIN": return 0x0b;
  }
}

export class DemoRigDriver {
  private state: RigState;
  private attached = false;
  private simTimer: ReturnType<typeof setInterval> | null = null;
  private tuneTimer: ReturnType<typeof setTimeout> | null = null;
  private tickCount = 0;

  constructor(
    private readonly profile: RigProfile,
    private readonly config: RigUserConfig,
    private readonly onStateChange: (next: RigState) => void,
    private readonly nowMs: () => number = () => Date.now(),
  ) {
    this.state = createInitialRigState(profile);
    this.onStateChange(this.state);
  }

  private get rigAddr(): number {
    return (this.config.civAddress > 0 ? this.config.civAddress : this.profile.defaultCivAddress) & 0xff;
  }

  private get ctrlAddr(): number {
    return this.config.controllerAddress & 0xff;
  }

  private patch(partial: Partial<RigState>): void {
    this.state = { ...this.state, ...partial };
    this.onStateChange(this.state);
  }

  private appendLog(direction: "TX" | "RX" | "SYS", text: string): void {
    const serialLogs = [...this.state.serialLogs, { timestampMs: this.nowMs(), direction, text }].slice(-MAX_SERIAL_LOGS);
    this.patch({ serialLogs });
  }

  attach(): void {
    if (this.attached) return;
    this.attached = true;
    this.tickCount = 0;
    this.patch({
      connection: "CONNECTED",
      detectedRigId: this.profile.defaultCivAddress,
      rigPowerOn: true,
      lastEvent: "离线演示",
      lastError: null,
    });
    this.appendLog("SYS", `启动 ${this.profile.modelName} 离线演示模式（模拟信号与表头响应）`);
    this.tickSimulation();
    if (this.simTimer) clearInterval(this.simTimer);
    this.simTimer = setInterval(() => {
      if (this.attached) this.tickSimulation();
    }, SIM_TICK_MS);
  }

  detach(): void {
    if (!this.attached) return;
    this.attached = false;
    if (this.simTimer) {
      clearInterval(this.simTimer);
      this.simTimer = null;
    }
    if (this.tuneTimer) {
      clearTimeout(this.tuneTimer);
      this.tuneTimer = null;
    }
    this.patch({
      connection: "DETACHED",
      isTransmitting: false,
      isVoiceTransmitting: false,
      tuningActive: false,
    });
  }

  close(): void {
    this.detach();
  }

  syncNow(): void {
    this.logExchange(0x03, [], "SYNC");
    this.tickSimulation();
  }

  setFrequency(hz: number): void {
    const clamped = Math.max(this.profile.frequencyMinHz, Math.min(this.profile.frequencyMaxHz, Math.round(hz)));
    this.patch({ frequencyHz: clamped });
    this.logExchange(0x05, encodeFrequencyBcd(clamped, 5), `FREQ ${clamped}`);
    this.tickSimulation();
  }

  setMode(mode: string, filterIndex?: number): void {
    const spec = this.profile.modes.find((m) => m.name.toLowerCase() === mode.toLowerCase());
    if (!spec) return;
    const fil = Math.max(1, Math.min(3, filterIndex ?? this.state.filterIndex));
    this.patch({ mode: spec.name, filterIndex: fil });
    const data = spec.civCode >= 0 ? [spec.civCode, fil] : [];
    this.logExchange(0x06, data, `MODE ${spec.name}`);
  }

  selectVfo(vfo: "A" | "B"): void {
    this.patch({ activeVfo: vfo });
    this.logExchange(0x07, [vfo === "B" ? 0x01 : 0x00], `VFO ${vfo}`);
  }

  swapVfo(): void {
    this.patch({
      frequencyHz: this.state.vfoBHz,
      vfoBHz: this.state.frequencyHz,
      mode: this.state.vfoBMode,
      vfoBMode: this.state.mode,
    });
    this.logExchange(0x07, [0xb0], "A/B");
    this.tickSimulation();
  }

  equalizeVfo(): void {
    this.patch({ vfoBHz: this.state.frequencyHz, vfoBMode: this.state.mode });
    this.logExchange(0x07, [0xa0], "A=B");
  }

  setSplit(on: boolean): void {
    this.patch({ splitOn: on });
    this.logExchange(0x0f, [on ? 0x01 : 0x00], `SPLIT ${on ? "ON" : "OFF"}`);
  }

  setToggle(kind: RigToggleKind, value: number): void {
    const v = value & 0xff;
    switch (kind) {
      case "PREAMP":
        this.patch({ preampCode: v });
        this.logExchange(0x16, [0x02, v], `PRE=${v}`);
        break;
      case "ATT":
        this.patch({ attCode: v });
        this.logExchange(0x11, [v], `ATT=${v}`);
        break;
      case "AGC":
        this.patch({ agcCode: v });
        this.logExchange(0x16, [0x12, v], `AGC=${v}`);
        break;
      case "NB":
        this.patch({ nbOn: v !== 0 });
        this.logExchange(0x16, [0x22, v !== 0 ? 1 : 0], "NB");
        break;
      case "NR":
        this.patch({ nrOn: v !== 0 });
        this.logExchange(0x16, [0x40, v !== 0 ? 1 : 0], "NR");
        break;
      case "ANF":
        this.patch({ anfOn: v !== 0 });
        this.logExchange(0x16, [0x41, v !== 0 ? 1 : 0], "ANF");
        break;
      case "COMP":
        this.patch({ compOn: v !== 0 });
        this.logExchange(0x16, [0x44, v !== 0 ? 1 : 0], "COMP");
        break;
      case "VOX":
        this.patch({ voxOn: v !== 0 });
        this.logExchange(0x16, [0x46, v !== 0 ? 1 : 0], "VOX");
        break;
      case "BK_IN":
        this.patch({ bkInOn: v !== 0 });
        this.logExchange(0x16, [0x47, v !== 0 ? 1 : 0], "BK-IN");
        break;
      case "DATA":
        this.patch({ dataMode: v !== 0 });
        this.logExchange(0x1a, [0x06, v !== 0 ? 1 : 0], "DATA");
        break;
      case "SPLIT":
        this.setSplit(v !== 0);
        break;
      case "TUNER":
        if (v === 2) {
          this.patch({ tunerOn: true, tuningActive: true, lastEvent: "ATU 调谐中..." });
          this.logExchange(0x1c, [0x01, 0x02], "TUNE");
          if (this.tuneTimer) clearTimeout(this.tuneTimer);
          this.tuneTimer = setTimeout(() => {
            if (this.attached) {
              this.patch({ tuningActive: false, swr: 1.1, lastEvent: "ATU 调谐完成 (SWR 1.1)" });
              this.appendLog("SYS", "模拟天调调谐完成，SWR = 1.1");
            }
          }, 1500);
        } else {
          if (this.tuneTimer) {
            clearTimeout(this.tuneTimer);
            this.tuneTimer = null;
          }
          this.patch({ tunerOn: v !== 0, tuningActive: false });
          this.logExchange(0x1c, [0x01, v !== 0 ? 1 : 0], "ATU");
        }
        break;
    }
    this.tickSimulation();
  }

  setSlider(kind: RigSliderKind, percent: number): void {
    const pct = Math.max(0, Math.min(100, Math.round(percent)));
    const bcd = encodeLevelBcd(percentToCivLevel(pct));
    const sub = sliderSubCmd(kind);
    if (kind === "RF_POWER") this.patch({ rfPowerPct: pct });
    else if (kind === "AF_GAIN") this.patch({ afGainPct: pct });
    else if (kind === "RF_GAIN") this.patch({ rfGainPct: pct });
    else if (kind === "SQL") this.patch({ sqlPct: pct });
    else if (kind === "MIC_GAIN") this.patch({ micGainPct: pct });
    else if (kind === "NR_LEVEL") this.patch({ nrLevelPct: pct });
    this.logExchange(0x14, [sub, bcd[0], bcd[1]], `${kind}=${pct}%`);
    this.tickSimulation();
  }

  setSoftPtt(on: boolean): void {
    this.patch({ isTransmitting: on, isVoiceTransmitting: on });
    this.logExchange(0x1c, [0x00, on ? 0x01 : 0x00], on ? "DEMO TX" : "DEMO RX");
    this.tickSimulation();
  }

  setRigPower(on: boolean): void {
    this.patch({
      rigPowerOn: on,
      isTransmitting: on ? this.state.isTransmitting : false,
      sMeterRaw: on ? this.state.sMeterRaw : 0,
      sMeterLabel: on ? this.state.sMeterLabel : "S0",
      sqlOpen: on ? this.state.sqlOpen : false,
    });
    this.logExchange(0x18, [on ? 0x01 : 0x00], on ? "PWR ON" : "PWR OFF");
    this.tickSimulation();
  }

  setVoiceTransmitting(tx: boolean): void {
    this.setSoftPtt(tx);
  }

  sendRaw(input: string): void {
    const trimmed = input.trim();
    if (!trimmed) return;
    if (this.profile.protocol === "YAESU_JSON_GATEWAY") {
      this.appendLog("TX", trimmed);
      this.appendLog("RX", `${trimmed} OK`);
      return;
    }
    const parsed = parseHexBytes(trimmed);
    if (!parsed || !parsed.length) {
      this.appendLog("SYS", `HEX 格式无效: ${trimmed}`);
      return;
    }
    const txFrame =
      parsed.length >= 6 && parsed[0] === CIV_PREAMBLE && parsed[parsed.length - 1] === CIV_TERMINATOR
        ? parsed
        : encodeFrame(this.rigAddr, this.ctrlAddr, parsed[0], parsed.slice(1));
    const rxFrame = encodeFrame(this.ctrlAddr, this.rigAddr, CIV_CMD_ACK);
    this.appendLog("TX", toHexString(txFrame));
    this.appendLog("RX", toHexString(rxFrame));
    this.patch({
      txBytesTotal: this.state.txBytesTotal + txFrame.length,
      rxBytesTotal: this.state.rxBytesTotal + rxFrame.length,
    });
  }

  onIncomingBytes(_bytes: number[]): void {
    // Ignored in offline demo mode.
  }

  clearSerialLog(): void {
    this.patch({ serialLogs: [], txBytesTotal: 0, rxBytesTotal: 0 });
  }

  private tickSimulation(): void {
    this.tickCount += 1;
    const phase = this.tickCount * 0.45;
    const cur = this.state;

    if (cur.rigPowerOn === false) {
      this.patch({
        sMeterRaw: 0,
        sMeterLabel: "S0",
        sqlOpen: false,
        powerPct: 0,
        alcPct: 0,
        vdRaw: 0,
        idRaw: 0,
      });
      return;
    }

    if (cur.isTransmitting) {
      const modWave = Math.round(Math.sin(phase * 1.9) * 6);
      const powerPct = Math.max(0, Math.min(100, cur.rfPowerPct + modWave));
      const swr = cur.tunerOn
        ? 1.1 + Math.abs(Math.sin(phase * 0.5)) * 0.12
        : 1.2 + ((cur.frequencyHz % 350_000) / 350_000) * 1.35;
      const alcBoost = cur.compOn ? 15 : 0;
      const alcPct = Math.max(0, Math.min(100, Math.round(cur.micGainPct * 0.72 + alcBoost + Math.sin(phase * 2.2) * 8)));
      const idRaw = Math.max(0, Math.min(241, Math.round(40 + powerPct * 1.6)));
      this.patch({
        sMeterRaw: 0,
        sMeterLabel: "S0",
        sqlOpen: false,
        powerPct,
        swr: Math.round(swr * 10) / 10,
        alcPct,
        vdRaw: 202,
        idRaw,
      });
    } else {
      let nearestDist = Number.POSITIVE_INFINITY;
      for (const freq of CALLING_STATIONS) {
        const d = Math.abs(cur.frequencyHz - freq);
        if (d < nearestDist) nearestDist = d;
      }
      const proximity = Math.max(0, 1 - nearestDist / 6_000);
      const qsb = Math.sin(phase) * 12 + Math.sin(phase * 0.37) * 6;
      const preGain = cur.preampCode * 26;
      const attLoss = cur.attCode * 1.5;
      const rfScale = 0.25 + 0.75 * (cur.rfGainPct / 100);
      const raw241 = Math.max(0, Math.min(241, Math.round((36 + proximity * 155 + qsb + preGain - attLoss) * rfScale)));
      const isYaesu = cur.protocol === "YAESU_JSON_GATEWAY";
      const sRaw = isYaesu ? Math.max(0, Math.min(15, Math.floor((raw241 * 15) / 241))) : raw241;
      const sLabel = isYaesu ? `S${Math.min(9, sRaw)}` : formatSMeter(raw241, this.profile.sMeterS9Raw);
      const sqlThreshold = Math.round(cur.sqlPct * 2.2);
      this.patch({
        sMeterRaw: sRaw,
        sMeterLabel: sLabel,
        sqlOpen: raw241 >= sqlThreshold,
        powerPct: 0,
        swr: 1.0,
        alcPct: 0,
        vdRaw: 208,
        idRaw: 20,
      });
    }
  }

  private logExchange(cmd: number, data: number[], label: string): void {
    if (this.profile.protocol === "YAESU_JSON_GATEWAY") {
      const txText = `CAT ${label}`;
      const rxText = "OK";
      this.appendLog("TX", txText);
      this.appendLog("RX", rxText);
      this.patch({
        txBytesTotal: this.state.txBytesTotal + txText.length,
        rxBytesTotal: this.state.rxBytesTotal + rxText.length,
      });
      return;
    }
    const txFrame = encodeFrame(this.rigAddr, this.ctrlAddr, cmd, data);
    const rxFrame = encodeFrame(this.ctrlAddr, this.rigAddr, CIV_CMD_ACK);
    this.appendLog("TX", toHexString(txFrame));
    this.appendLog("RX", toHexString(rxFrame));
    this.patch({
      txBytesTotal: this.state.txBytesTotal + txFrame.length,
      rxBytesTotal: this.state.rxBytesTotal + rxFrame.length,
    });
  }
}
