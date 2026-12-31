export type RigBrand = "ICOM" | "YAESU" | "KENWOOD" | "XIEGU";

export type RigProtocolFamily = "ICOM_CIV" | "YAESU_JSON_GATEWAY";

export type RigTransportKind = "NRL_COM" | "NRL_JSON";

export type RigPttPolicy = "HARDWARE_ONLY" | "CIV_AND_NRL";

export type RigUiSkin = "REALISTIC_PANEL" | "MODERN_CARD";

export type RigConnectionState = "DETACHED" | "CONNECTING" | "CONNECTED" | "ERROR";

export type RigMeterKind = "S_METER" | "POWER" | "SWR" | "ALC" | "COMP" | "VD" | "ID";

export type RigToggleKind =
  | "PREAMP"
  | "ATT"
  | "AGC"
  | "NB"
  | "NR"
  | "ANF"
  | "COMP"
  | "VOX"
  | "BK_IN"
  | "DATA"
  | "SPLIT"
  | "TUNER";

export type RigSliderKind = "RF_POWER" | "AF_GAIN" | "RF_GAIN" | "SQL" | "MIC_GAIN" | "NR_LEVEL";

export interface RigOption {
  label: string;
  code: number;
}

export interface RigModeSpec {
  name: string;
  civCode: number;
}

export interface RigBandPreset {
  label: string;
  frequencyHz: number;
  defaultMode: string;
}

export interface RigCapabilities {
  supportsSoftPtt: boolean;
  supportsTuner: boolean;
  supportsPowerControl: boolean;
  supportsDualVfoRead: boolean;
  supportsVfoControl: boolean;
  supportsSplit: boolean;
  supportsDataMode: boolean;
  supportsFilterSelect: boolean;
  supportsSqlStatus: boolean;
  meters: RigMeterKind[];
  toggles: RigToggleKind[];
  sliders: RigSliderKind[];
  preampOptions: RigOption[];
  attOptions: RigOption[];
  agcOptions: RigOption[];
}

export interface RigProfile {
  id: string;
  brand: RigBrand;
  brandName: string;
  modelName: string;
  subtitle: string;
  protocol: RigProtocolFamily;
  defaultTransport: RigTransportKind;
  defaultCivAddress: number;
  defaultBaudRate: number;
  maxPowerWatts: number;
  frequencyMinHz: number;
  frequencyMaxHz: number;
  modes: RigModeSpec[];
  bands: RigBandPreset[];
  defaultPttPolicy: RigPttPolicy;
  sMeterS9Raw: number;
  capabilities: RigCapabilities;
}

export interface RigUserConfig {
  selectedProfileId: string;
  civAddress: number;
  controllerAddress: number;
  baudRate: number;
  pttPolicy: RigPttPolicy;
  pollIntervalMs: number;
  filterEcho: boolean;
  uiSkin: RigUiSkin;
  demoMode: boolean;
}

export interface RigFavorite {
  id: string;
  label: string;
  frequencyHz: number;
  mode: string;
}

export interface RigSerialLogEntry {
  timestampMs: number;
  direction: "TX" | "RX" | "SYS";
  text: string;
}

export interface RigState {
  profileId: string;
  brand: RigBrand;
  brandName: string;
  modelName: string;
  protocol: RigProtocolFamily;
  transport: RigTransportKind;
  connection: RigConnectionState;
  capabilities: RigCapabilities;
  modes: string[];
  bands: RigBandPreset[];
  frequencyMinHz: number;
  frequencyMaxHz: number;
  maxPowerWatts: number;
  sMeterS9Raw: number;
  activeVfo: "A" | "B";
  frequencyHz: number;
  vfoBHz: number;
  mode: string;
  vfoBMode: string;
  filterIndex: number;
  dataMode: boolean;
  splitOn: boolean;
  isTransmitting: boolean;
  isVoiceTransmitting: boolean;
  rigPowerOn: boolean | null;
  sMeterRaw: number;
  sMeterLabel: string;
  sqlOpen: boolean;
  powerPct: number;
  swr: number;
  alcPct: number;
  compPct: number;
  vdRaw: number;
  idRaw: number;
  rfPowerPct: number;
  afGainPct: number;
  rfGainPct: number;
  sqlPct: number;
  micGainPct: number;
  nrLevelPct: number;
  preampCode: number;
  attCode: number;
  agcCode: number;
  nbOn: boolean;
  nrOn: boolean;
  anfOn: boolean;
  compOn: boolean;
  voxOn: boolean;
  bkInOn: boolean;
  tunerOn: boolean;
  tuningActive: boolean;
  detectedRigId: number | null;
  lastError: string | null;
  lastEvent: string;
  serialLogs: RigSerialLogEntry[];
  txBytesTotal: number;
  rxBytesTotal: number;
}

export function formatHexByte(value: number): string {
  return (value & 0xff).toString(16).toUpperCase().padStart(2, "0");
}

export const RigMeterMath = {
  normalizeSwr(swr: number): number {
    if (Number.isNaN(swr) || swr < 1.0) return 1.0;
    return swr;
  },

  /**
   * Converts Icom CI-V meter command (0x15 0x12) raw value (0..255) into SWR in [1.0, +Inf].
   * Reflection coefficient mapping: gamma = raw / 241.0.
   *   0 -> 1.0, 48 -> 1.5, 80 -> 2.0, 120 -> 3.0, 241+ -> Infinity
   */
  civRawToSwr(raw: number): number {
    if (raw <= 0) return 1.0;
    if (raw >= 241) return Number.POSITIVE_INFINITY;
    const gamma = raw / 241.0;
    return (1.0 + gamma) / (1.0 - gamma);
  },

  /**
   * Non-linear SWR progress based on reflection coefficient |Γ| = (SWR - 1) / (SWR + 1) in [0, 1].
   */
  swrProgress(swr: number): number {
    const s = RigMeterMath.normalizeSwr(swr);
    if (!Number.isFinite(s)) return 1.0;
    return Math.max(0, Math.min(1, (s - 1.0) / (s + 1.0)));
  },

  formatSwr(swr: number): string {
    const s = RigMeterMath.normalizeSwr(swr);
    if (!Number.isFinite(s) || s >= 10.0) return "∞";
    return s.toFixed(1);
  },
};

export function createInitialRigState(profile: RigProfile): RigState {
  const defaultBand = profile.bands.find((b) => b.label === "20m") ?? profile.bands[0];
  return {
    profileId: profile.id,
    brand: profile.brand,
    brandName: profile.brandName,
    modelName: profile.modelName,
    protocol: profile.protocol,
    transport: profile.defaultTransport,
    connection: "DETACHED",
    capabilities: profile.capabilities,
    modes: profile.modes.map((m) => m.name),
    bands: profile.bands,
    frequencyMinHz: profile.frequencyMinHz,
    frequencyMaxHz: profile.frequencyMaxHz,
    maxPowerWatts: profile.maxPowerWatts,
    sMeterS9Raw: profile.sMeterS9Raw,
    activeVfo: "A",
    frequencyHz: defaultBand?.frequencyHz ?? 14_270_000,
    vfoBHz: 7_050_000,
    mode: defaultBand?.defaultMode ?? profile.modes[0]?.name ?? "USB",
    vfoBMode: "LSB",
    filterIndex: 1,
    dataMode: false,
    splitOn: false,
    isTransmitting: false,
    isVoiceTransmitting: false,
    rigPowerOn: null,
    sMeterRaw: 0,
    sMeterLabel: "S0",
    sqlOpen: false,
    powerPct: 50,
    swr: 1.0,
    alcPct: 0,
    compPct: 0,
    vdRaw: 0,
    idRaw: 0,
    rfPowerPct: 50,
    afGainPct: 35,
    rfGainPct: 100,
    sqlPct: 0,
    micGainPct: 50,
    nrLevelPct: 40,
    preampCode: profile.capabilities.preampOptions[0]?.code ?? 0x00,
    attCode: profile.capabilities.attOptions[0]?.code ?? 0x00,
    agcCode: profile.capabilities.agcOptions[0]?.code ?? 0x01,
    nbOn: false,
    nrOn: false,
    anfOn: false,
    compOn: false,
    voxOn: false,
    bkInOn: false,
    tunerOn: false,
    tuningActive: false,
    detectedRigId: null,
    lastError: null,
    lastEvent: "",
    serialLogs: [],
    txBytesTotal: 0,
    rxBytesTotal: 0,
  };
}
