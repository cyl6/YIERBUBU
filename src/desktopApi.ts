import type { Character } from './bearScene';

interface PetWindow {
  startDragging(): Promise<void>;
  listen<T>(event: string, callback: (event: { payload: T }) => void): Promise<() => void>;
}

export interface PetPreferences {
  character: Character;
  scale: number;
  opacity: number;
  alwaysOnTop: boolean;
  keyProjection: boolean;
  devicesFacePet: boolean;
}

export type PreferenceChange =
  | {
      [Name in keyof PetPreferences]: { kind: Name; value: PetPreferences[Name] };
    }[keyof PetPreferences]
  | { kind: 'autostart'; value: boolean };

export interface PetWindowState {
  visible: boolean;
  inputEnabled: boolean;
}

export interface PetSettings extends PetWindowState {
  preferences: PetPreferences;
  autostart: boolean;
  saveFailed: boolean;
  macosInput?: MacosInputStatus;
}

export type MacosInputStatus = 'running' | 'paused' | 'suspended' | 'needsPermission' | 'unavailable' | 'unsupported';

declare global {
  interface Window {
    __TAURI__?: {
      window: { getCurrentWindow(): PetWindow };
      core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> };
    };
  }
}

export const tauri = window.__TAURI__;
