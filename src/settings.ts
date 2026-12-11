import './settings.css';
import { tauri, type MacosInputStatus, type PetPreferences, type PetSettings, type PreferenceChange } from './desktopApi';

const form = document.querySelector<HTMLFormElement>('#settings')!;
const fields = document.querySelector<HTMLFieldSetElement>('#settings-fields')!;
const status = document.querySelector<HTMLParagraphElement>('#settings-status')!;
const storageError = document.querySelector<HTMLDivElement>('#settings-storage-error')!;
const storageStatus = document.querySelector<HTMLParagraphElement>('#settings-storage-status')!;
const retrySave = document.querySelector<HTMLButtonElement>('#retry-settings-save')!;
const ranges = (['scale', 'opacity'] as const).map((kind) => ({
  kind,
  input: document.querySelector<HTMLInputElement>(`#pet-${kind}`)!,
  output: document.querySelector<HTMLOutputElement>(`#${kind}-value`)!,
}));
const deviceDirection = document.querySelector<HTMLSelectElement>('#device-direction')!;
const options = [...form.querySelectorAll<HTMLInputElement>('input[type="radio"], input[type="checkbox"]')];
const macosInput = document.querySelector<HTMLDivElement>('#macos-input')!;
const macosInputAction = document.querySelector<HTMLButtonElement>('#macos-input-action')!;
const macosInputStatus = document.querySelector<HTMLParagraphElement>('#macos-input-status')!;
const macosInputLabels: Record<MacosInputStatus, { action?: string; detail: string }> = {
  running: { action: '暂停', detail: '桌宠可在后台响应键鼠。' },
  paused: { action: '恢复', detail: '全局键鼠同步已暂停。' },
  suspended: { action: '关闭同步', detail: '桌宠隐藏、暂停或设置窗口聚焦时会暂时停止键鼠同步。' },
  needsPermission: {
    action: '请求授权',
    detail: '请在系统设置的「隐私与安全性 → 输入监控」中允许 YIERBUBU。若系统提示，请重新打开应用。',
  },
  unavailable: { action: '重试', detail: '暂时无法开启键鼠同步，请重试或重新打开应用。' },
  unsupported: { detail: '全局键鼠同步需要 macOS 10.15 或更高版本。' },
};
let macosInputState: MacosInputStatus | undefined;
let macosInputUpdating = false;
let macosInputRefreshPending = false;
let saving = Promise.resolve();
let storageStatusVersion = 0;

type PreferenceKind = PreferenceChange['kind'];
type AppliedPreferences = PetPreferences & { autostart: boolean };

const preferenceLabels: Record<PreferenceKind, string> = {
  character: '角色',
  scale: '尺寸',
  opacity: '透明度',
  alwaysOnTop: '始终置顶',
  keyProjection: '按键投影',
  devicesFacePet: '键鼠方向',
  autostart: '开机自启动',
};
const latestChanges = new Map<PreferenceKind, PreferenceChange>();
const errors = new Map<PreferenceKind | 'load' | 'macosInput', string>();
let appliedPreferences: AppliedPreferences | undefined;

function displayPercentage(input: HTMLInputElement, output: HTMLOutputElement): void {
  const label = `${input.value}%`;
  output.value = label;
  input.setAttribute('aria-valuetext', label);
}

function displayPreference(kind: PreferenceKind, value: AppliedPreferences[PreferenceKind]): void {
  const range = ranges.find(range => range.kind === kind);
  if (range) {
    range.input.value = String(value);
    displayPercentage(range.input, range.output);
  } else if (kind === 'devicesFacePet') {
    deviceDirection.value = String(value);
  } else {
    for (const input of options) {
      if (input.name === kind) input.checked = input.type === 'radio' ? input.value === String(value) : value === true;
    }
  }
}

function setError(kind: PreferenceKind | 'load' | 'macosInput', message?: string, error?: unknown): void {
  if (message) errors.set(kind, message);
  else errors.delete(kind);
  if (error) console.error(message, error);
  status.textContent = [...errors.values()].join(' ');
  status.hidden = errors.size === 0;
}

function displayStorageError(failed: boolean): void {
  storageError.hidden = !failed;
  if (failed) storageStatus.textContent = '改动已生效，但暂时无法保存。重启后可能恢复旧设置。';
}

async function loadSettings(): Promise<void> {
  if (!tauri) {
    setError('load', '请从桌宠打开设置。');
    return;
  }
  await tauri.window.getCurrentWindow().listen<boolean>('pet-settings-save-failed', ({ payload }) => {
    storageStatusVersion++;
    displayStorageError(payload);
  }).catch(error => console.error('无法监听设置保存状态', error));
  const storageVersionAtRead = storageStatusVersion;
  try {
    const { preferences, autostart, macosInput, saveFailed } = await tauri.core.invoke<PetSettings>('get_pet_settings');
    appliedPreferences = { ...preferences, autostart };
    for (const kind of Object.keys(preferenceLabels) as PreferenceKind[]) {
      displayPreference(kind, appliedPreferences[kind]);
    }
    if (storageStatusVersion === storageVersionAtRead) displayStorageError(saveFailed);
    displayMacosInput(macosInput);
    fields.disabled = false;
  } catch (error) {
    setError('load', '读取设置失败。', error);
  }
}

retrySave.addEventListener('click', async () => {
  if (!tauri) return;
  const storageVersionAtRetry = storageStatusVersion;
  retrySave.disabled = true;
  try {
    await tauri.core.invoke('retry_pet_settings_save');
    if (storageStatusVersion === storageVersionAtRetry) displayStorageError(false);
  } catch (error) {
    console.error('重试保存设置失败', error);
    storageStatus.textContent = '仍无法保存设置，请稍后重试。';
  } finally {
    retrySave.disabled = false;
  }
});

function displayMacosInput(state: MacosInputStatus | undefined): void {
  macosInputState = state;
  macosInput.hidden = state === undefined;
  if (state === undefined) return;
  const { action, detail } = macosInputLabels[state];
  macosInputAction.hidden = action === undefined;
  macosInputAction.textContent = action ?? '';
  macosInputStatus.textContent = detail;
}

async function updateMacosInput(enabled?: boolean): Promise<void> {
  if (!tauri || macosInputState === undefined) return;
  const refreshing = enabled === undefined;
  if (macosInputUpdating) {
    if (refreshing) macosInputRefreshPending = true;
    return;
  }
  macosInputUpdating = true;
  macosInputAction.disabled = true;
  try {
    if (refreshing) {
      const settings = await tauri.core.invoke<PetSettings>('get_pet_settings');
      displayMacosInput(settings.macosInput);
    } else {
      displayMacosInput(await tauri.core.invoke<MacosInputStatus>('set_macos_input', { enabled }));
      setError('macosInput');
    }
  } catch (error) {
    setError('macosInput', refreshing ? '读取键鼠同步状态失败。' : '更新键鼠同步状态失败。', error);
  } finally {
    macosInputUpdating = false;
    macosInputAction.disabled = false;
    if (macosInputRefreshPending) {
      macosInputRefreshPending = false;
      void updateMacosInput();
    }
  }
}

window.addEventListener('focus', () => {
  void updateMacosInput();
});

macosInputAction.addEventListener('click', () => {
  const enabled = macosInputState === 'running' || macosInputState === 'suspended';
  void updateMacosInput(!enabled);
});

function preferenceFor(input: EventTarget | null): PreferenceChange | undefined {
  if (input === deviceDirection) return { kind: 'devicesFacePet', value: deviceDirection.value === 'true' };
  if (!(input instanceof HTMLInputElement)) return;
  switch (input.name) {
    case 'character':
      return { kind: 'character', value: input.value === '布布' ? '布布' : '一二' };
    case 'alwaysOnTop':
      return { kind: 'alwaysOnTop', value: input.checked };
    case 'keyProjection':
      return { kind: 'keyProjection', value: input.checked };
    case 'autostart':
      return { kind: 'autostart', value: input.checked };
  }
}

async function savePreference(change: PreferenceChange): Promise<void> {
  if (!tauri || !appliedPreferences) return;
  const { kind, value } = change;
  try {
    await tauri.core.invoke('set_pet_preference', { change });
    appliedPreferences = { ...appliedPreferences, [kind]: value };
    setError(kind);
  } catch (error) {
    setError(kind, `更新「${preferenceLabels[kind]}」失败。`, error);
    if (latestChanges.get(kind) !== change) return;
    try {
      const { preferences, autostart } = await tauri.core.invoke<PetSettings>('get_pet_settings');
      appliedPreferences = { ...preferences, autostart };
    } catch (readError) {
      console.error('重新读取设置失败', readError);
    }
    if (latestChanges.get(kind) === change) displayPreference(kind, appliedPreferences[kind]);
  }
}

for (const { kind, input, output } of ranges) {
  const slider: { pending?: PreferenceChange; queued: boolean } = { queued: false };
  input.addEventListener('input', () => {
    displayPercentage(input, output);
    const change: PreferenceChange = { kind, value: input.valueAsNumber };
    slider.pending = change;
    latestChanges.set(kind, change);
    if (slider.queued) return;
    slider.queued = true;
    saving = saving.then(async () => {
      // 拖动快于设置更新时，跳过中间值，保留最后一次选择。
      while (slider.pending) {
        const change = slider.pending;
        slider.pending = undefined;
        await savePreference(change);
      }
      slider.queued = false;
    });
  });
}

form.addEventListener('submit', (event) => event.preventDefault());
form.addEventListener('change', (event) => {
  const change = preferenceFor(event.target);
  if (!change) return;
  latestChanges.set(change.kind, change);
  saving = saving.then(() => savePreference(change));
});

void loadSettings();
