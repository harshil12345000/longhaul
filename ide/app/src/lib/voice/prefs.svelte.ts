// Voice preferences, kept in this browser profile (localStorage `longhaul.*.voice`), like the other small prefs.
import { storageKey } from "../state/storageKey";

const KEY = storageKey("voice");

export interface VoicePrefsSaved {
  enabled: boolean;
  language: string;
  /** Push to talk combo, for example "Ctrl+Space". A Settings > Keybindings entry "voice.talk" wins. */
  key: string;
  /** Send the message when dictation stops. Off by default: you review and press Enter. */
  sendAfter: boolean;
  /** Microphone device id; empty means the Windows default. */
  micId: string;
}

export const VOICE_DEFAULTS: VoicePrefsSaved = { enabled: true, language: "en", key: "Ctrl+Space", sendAfter: false, micId: "" };

function load(): VoicePrefsSaved {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<VoicePrefsSaved>;
    return {
      enabled: v.enabled !== false,
      language: typeof v.language === "string" ? v.language : "en",
      key: typeof v.key === "string" && v.key ? v.key : VOICE_DEFAULTS.key,
      sendAfter: v.sendAfter === true,
      micId: typeof v.micId === "string" ? v.micId : "",
    };
  } catch {
    return { ...VOICE_DEFAULTS };
  }
}

class VoicePrefs {
  enabled = $state(true);
  language = $state("en");
  key = $state(VOICE_DEFAULTS.key);
  sendAfter = $state(false);
  micId = $state("");

  constructor() {
    const v = load();
    this.enabled = v.enabled;
    this.language = v.language;
    this.key = v.key;
    this.sendAfter = v.sendAfter;
    this.micId = v.micId;
  }

  set(patch: Partial<VoicePrefsSaved>): void {
    if (patch.enabled !== undefined) this.enabled = patch.enabled;
    if (patch.language !== undefined) this.language = patch.language;
    if (patch.key !== undefined) this.key = patch.key || VOICE_DEFAULTS.key;
    if (patch.sendAfter !== undefined) this.sendAfter = patch.sendAfter;
    if (patch.micId !== undefined) this.micId = patch.micId;
    try {
      localStorage.setItem(
        KEY,
        JSON.stringify({ enabled: this.enabled, language: this.language, key: this.key, sendAfter: this.sendAfter, micId: this.micId } satisfies VoicePrefsSaved),
      );
    } catch {
      /* not remembered */
    }
  }
}

export const voicePrefs = new VoicePrefs();
