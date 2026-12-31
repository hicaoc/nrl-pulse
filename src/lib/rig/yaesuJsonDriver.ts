import { createInitialRigState, RigMeterMath, type RigProfile, type RigSliderKind, type RigState, type RigToggleKind } from "./models";

export class YaesuJsonDriver {
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private initTimer: ReturnType<typeof setTimeout> | null = null;
  private reqCounter = 0;
  private pendingParams = new Map<string, string>();
  private state: RigState;
  private attached = false;

  constructor(
    private readonly profile: RigProfile,
    private readonly sendText: (text: string) => Promise<void> | void,
    private readonly onStateChange: (next: RigState) => void,
  ) {
    this.state = createInitialRigState(profile);
    this.onStateChange(this.state);
  }

  private patch(partial: Partial<RigState>): void {
    this.state = { ...this.state, ...partial };
    this.onStateChange(this.state);
  }

  attach(): void {
    if (this.attached) return;
    this.attached = true;
    this.patch({ connection: "CONNECTING", lastError: null });
    this.send("app_active", {}, false);
    this.heartbeatTimer = setInterval(() => {
      if (this.attached) this.send("app_active", {}, false);
    }, 2000);
    this.initTimer = setTimeout(() => {
      if (this.attached) this.syncNow();
    }, 1000);
  }

  detach(): void {
    if (this.attached) {
      this.send("app_inactive", {}, false);
    }
    this.attached = false;
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
    if (this.initTimer) {
      clearTimeout(this.initTimer);
      this.initTimer = null;
    }
    this.pendingParams.clear();
    this.patch({ connection: "DETACHED", isTransmitting: false });
  }

  close(): void {
    this.detach();
  }

  syncNow(): void {
    for (const name of ["power", "agc", "dnr", "dnr_level", "nb", "preamp", "comp", "comp_level"]) {
      this.getParam(name);
    }
  }

  setFrequency(hz: number): void {
    const value = Math.max(this.state.frequencyMinHz, Math.min(this.state.frequencyMaxHz, Math.round(hz)));
    this.patch({ frequencyHz: value });
    this.send("set_freq", { hz: value });
  }

  setMode(mode: string): void {
    this.patch({ mode });
    this.send("set_mode", { mode });
  }

  setToggle(kind: RigToggleKind, code: number): void {
    switch (kind) {
      case "NB":
        this.patch({ nbOn: code !== 0 });
        this.send("set_param", { param: "nb", value: code !== 0 });
        break;
      case "NR":
        this.patch({ nrOn: code !== 0 });
        this.send("set_param", { param: "dnr", value: code !== 0 });
        break;
      case "COMP":
        this.patch({ compOn: code !== 0 });
        this.send("set_param", { param: "comp", value: code !== 0 });
        break;
      case "AGC": {
        const label = code === 1 ? "FAST" : code === 2 ? "MID" : "SLOW";
        this.patch({ agcCode: code });
        this.send("set_param", { param: "agc", value: label });
        break;
      }
      case "PREAMP": {
        const label = code === 0 ? "IPO" : code === 1 ? "AMP1" : "AMP2";
        this.patch({ preampCode: code });
        this.send("set_param", { param: "preamp", value: label });
        break;
      }
      default:
        break;
    }
  }

  setSlider(kind: RigSliderKind, percent: number): void {
    const pct = Math.max(0, Math.min(100, Math.round(percent)));
    if (kind === "RF_POWER") {
      this.patch({ rfPowerPct: pct, powerPct: pct });
      this.send("set_param", { param: "power", value: pct });
    } else if (kind === "NR_LEVEL") {
      const level = Math.max(1, Math.min(15, Math.round((pct / 100) * 15)));
      this.patch({ nrLevelPct: pct });
      this.send("set_param", { param: "dnr_level", value: level });
    }
  }

  setManualPtt(on: boolean): void {
    this.patch({ isTransmitting: on, isVoiceTransmitting: on });
    this.send("ptt", { tx: on });
  }

  sendRawCat(command: string): void {
    this.send("cat", { cmd: command });
  }

  handleIncoming(content: string): boolean {
    if (!content.startsWith("[json]")) return false;
    let json: Record<string, unknown>;
    try {
      json = JSON.parse(content.slice(6).replace(/\0+$/, "")) as Record<string, unknown>;
    } catch {
      return false;
    }
    if (json.kind !== "radio") return false;
    const op = String(json.op ?? "");
    if (op === "hello") {
      const caps = json.radio_caps as Record<string, unknown> | undefined;
      const modes = Array.isArray(caps?.modes) ? caps.modes.map(String) : this.state.modes;
      const range = Array.isArray(caps?.freq_range_hz) ? caps.freq_range_hz : null;
      const lo = range && range.length === 2 ? Number(range[0]) : this.state.frequencyMinHz;
      const hi = range && range.length === 2 ? Number(range[1]) : this.state.frequencyMaxHz;
      this.patch({
        connection: "CONNECTED",
        modelName: typeof json.radio_model === "string" && json.radio_model ? json.radio_model : this.state.modelName,
        modes,
        frequencyMinHz: lo > 0 && lo <= hi ? lo : this.state.frequencyMinHz,
        frequencyMaxHz: lo > 0 && lo <= hi ? hi : this.state.frequencyMaxHz,
      });
    } else if (op === "state") {
      const sMeter = typeof json.smeter === "number" ? json.smeter : this.state.sMeterRaw;
      this.patch({
        connection: "CONNECTED",
        frequencyHz: typeof json.hz === "number" ? json.hz : this.state.frequencyHz,
        mode: typeof json.mode === "string" ? json.mode : this.state.mode,
        isTransmitting: typeof json.tx === "boolean" ? json.tx : this.state.isTransmitting,
        sMeterRaw: sMeter,
        sMeterLabel: `S${Math.max(0, Math.min(9, sMeter))}`,
        powerPct: typeof json.power_pct === "number" ? json.power_pct : this.state.powerPct,
        rfPowerPct: typeof json.power_pct === "number" ? json.power_pct : this.state.rfPowerPct,
        swr: typeof json.swr === "number" ? RigMeterMath.normalizeSwr(json.swr) : this.state.swr,
        alcPct: typeof json.alc === "number" ? json.alc : this.state.alcPct,
      });
    } else if (op === "ack") {
      const req = String(json.req ?? "");
      const param = this.pendingParams.get(req);
      this.pendingParams.delete(req);
      if (!json.ok) {
        if (!param) this.patch({ lastError: String(json.err ?? "error") });
        return true;
      }
      if (param && "data" in json) {
        this.applyParam(param, String(json.data ?? ""));
      }
    } else if (op === "event") {
      const name = String(json.name ?? "");
      const isErr = name === "tx_inhibited" || name === "cat_timeout" || name === "device_disconnected";
      this.patch({
        lastEvent: name,
        lastError: isErr ? `事件: ${name}` : this.state.lastError,
      });
    }
    return true;
  }

  private getParam(name: string): void {
    const req = this.nextReq();
    this.pendingParams.set(req, name);
    this.send("get_param", { param: name }, true, req);
  }

  private applyParam(name: string, raw: string): void {
    if (name === "power") {
      const v = parseInt(raw, 10);
      if (!Number.isNaN(v)) this.patch({ powerPct: v, rfPowerPct: v });
    } else if (name === "agc") {
      const u = raw.toUpperCase();
      this.patch({ agcCode: u === "FAST" ? 1 : u === "MID" ? 2 : 3 });
    } else if (name === "dnr") {
      this.patch({ nrOn: raw === "true" });
    } else if (name === "dnr_level") {
      const v = parseInt(raw, 10);
      if (!Number.isNaN(v)) this.patch({ nrLevelPct: Math.round((Math.max(1, Math.min(15, v)) / 15) * 100) });
    } else if (name === "nb") {
      this.patch({ nbOn: raw === "true" });
    } else if (name === "preamp") {
      const u = raw.toUpperCase();
      this.patch({ preampCode: u === "IPO" || u === "OFF" ? 0 : u === "AMP1" ? 1 : 2 });
    } else if (name === "comp") {
      this.patch({ compOn: raw === "true" });
    }
  }

  private send(op: string, extra: Record<string, unknown> = {}, expectAck = true, req?: string): void {
    if (!this.attached && op !== "app_active") return;
    const payload: Record<string, unknown> = { kind: "radio", op, ...extra };
    const id = req ?? (expectAck ? this.nextReq() : null);
    if (id) payload.req = id;
    void this.sendText(`[json]${JSON.stringify(payload)}`);
  }

  private nextReq(): string {
    return `y${++this.reqCounter}`;
  }
}
