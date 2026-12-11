import { expect, test, type Page } from '@playwright/test';
import { createHash } from 'node:crypto';
import type { PetSettings, PreferenceChange } from '../src/desktopApi';

declare global {
  interface Window {
    drawCounts: { frames: number; backspace: number; a: number };
    desktopTest: {
      emit(name: string, payload?: unknown): void;
      autostartAllowed: boolean;
      writesAllowed: boolean;
      menuPreloads: number;
    };
  }
}

async function freezeTime(page: Page, localTime = '2026-01-15T14:00:00+08:00', randomValue = 0.75): Promise<void> {
  const time = new Date(localTime);
  await page.clock.install({ time: time.getTime() - 1000 });
  await page.clock.pauseAt(time);
  await page.addInitScript(value => { Math.random = () => value; }, randomValue);
}

async function desktopMock(page: Page): Promise<void> {
  const settings: PetSettings = {
    preferences: {
      character: '一二', scale: 100, opacity: 100, alwaysOnTop: true, keyProjection: false, devicesFacePet: false,
    },
    visible: true,
    inputEnabled: true,
    autostart: false,
    saveFailed: false,
  };

  await page.addInitScript((settings) => {
    const listeners = new Map<string, (event: { payload: unknown }) => void>();
    window.desktopTest = {
      emit: (name, payload) => listeners.get(name)?.({ payload }),
      autostartAllowed: false,
      writesAllowed: true,
      menuPreloads: 0,
    };
    const reportSave = () => {
      settings.saveFailed = !window.desktopTest.writesAllowed;
      window.desktopTest.emit('pet-settings-save-failed', settings.saveFailed);
    };

    Object.assign(window, { __TAURI__: {
      window: { getCurrentWindow: () => ({
        listen: async (name: string, callback: (event: { payload: unknown }) => void) => {
          listeners.set(name, callback);
          return () => listeners.delete(name);
        },
      }) },
      core: { invoke: async (command: string, args?: { change: PreferenceChange }) => {
        switch (command) {
          case 'get_pet_settings': return settings;
          case 'preload_pet_menu':
            window.desktopTest.menuPreloads++;
            return;
          case 'set_pet_preference': {
            const change = args!.change;
            if (change.kind === 'autostart') {
              if (!window.desktopTest.autostartAllowed) throw new Error('Autostart denied');
              settings.autostart = change.value;
            } else {
              settings.preferences = { ...settings.preferences, [change.kind]: change.value };
              if (change.kind === 'opacity' || change.kind === 'scale') setTimeout(reportSave, 250);
            }
            return;
          }
          case 'retry_pet_settings_save':
            reportSave();
            if (settings.saveFailed) throw new Error('Storage unavailable');
            return;
          default: throw new Error(`Unexpected Tauri command ${command}`);
        }
      } },
    } });
  }, settings);
}

async function countSceneDraws(page: Page): Promise<void> {
  await page.addInitScript(() => {
    window.drawCounts = { frames: 0, backspace: 0, a: 0 };
    const proto = CanvasRenderingContext2D.prototype;
    const clear = proto.clearRect;
    proto.clearRect = function (...args) {
      if (this.canvas.id === 'bear-scene') window.drawCounts.frames++;
      clear.apply(this, args);
    };
    const text = proto.fillText;
    proto.fillText = function (...args) {
      if (args[0] === 'Backspace') window.drawCounts.backspace++;
      if (args[0] === 'A') window.drawCounts.a++;
      text.apply(this, args);
    };
  });
}

test('enabling reduced motion during entrance keeps idle scheduling and wake-up', async ({ page }) => {
  await freezeTime(page);
  await page.goto('/');
  const canvas = page.locator('#bear-scene');
  await expect(canvas).toHaveAttribute('aria-label', '一二正在从键盘后粗现');
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.clock.runFor(160);
  await expect(canvas).toHaveAttribute('aria-label', '一二坐在键盘和鼠标前');
  await page.clock.fastForward(120_001);
  await expect(canvas).toHaveAttribute('aria-label', '一二正在偷偷玩手机');
  await page.clock.fastForward(360_000);
  await expect(canvas).toHaveAttribute('aria-label', '一二正在打瞌睡');
  await page.keyboard.press('a');
  await expect(canvas).toHaveAttribute('aria-label', '一二坐在键盘和鼠标前');
});

test('long idle switches to sleep at 23:00', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await freezeTime(page, '2026-01-15T22:57:00+08:00');
  await page.goto('/');
  const canvas = page.locator('#bear-scene');
  await page.clock.fastForward(179_999);
  await expect(canvas).toHaveAttribute('aria-label', '一二正在偷偷玩手机');
  await page.clock.fastForward(2);
  await expect(canvas).toHaveAttribute('aria-label', '一二正在打瞌睡');
});

for (const { activity, idleLabel, randomValue } of [
  { activity: 'phone', idleLabel: '一二正在偷偷玩手机', randomValue: 0.75 },
  { activity: 'fishing', idleLabel: '一二正在摸鱼', randomValue: 0.4 },
]) {
  test(`sleep entry from ${activity} draws once per animation frame and wakes on the first key`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await freezeTime(page, undefined, randomValue);
    await page.goto('/');
    const canvas = page.locator('#bear-scene');
    await page.clock.runFor(3_200);
    await page.clock.fastForward(120_000);
    await expect(canvas).toHaveAttribute('aria-label', idleLabel);
    await page.clock.runFor(2_000);

    const sleepLabel = '一二正在打瞌睡';
    const drawsByFrame = await canvas.evaluateHandle((element, label) => {
      const counts = new Map<number, number>();
      const ctx = (element as HTMLCanvasElement).getContext('2d')!;
      const clear = ctx.clearRect.bind(ctx);
      let draws = 0;
      ctx.clearRect = (...args) => {
        draws++;
        clear(...args);
      };
      const requestFrame = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = callback => requestFrame(time => {
        const before = draws;
        callback(time);
        if (draws > before && element.getAttribute('aria-label') === label) {
          counts.set(time, (counts.get(time) ?? 0) + draws - before);
        }
      });
      return counts;
    }, sleepLabel);

    await page.clock.fastForward(360_000);
    await page.clock.runFor(1_650);
    await expect(canvas).toHaveAttribute('aria-label', sleepLabel);
    const drawsPerFrame = await drawsByFrame.evaluate(counts => [...counts.values()]);
    expect(drawsPerFrame.length).toBeGreaterThan(5);
    expect(Math.max(...drawsPerFrame)).toBe(1);

    await page.keyboard.down('a');
    await expect(canvas).toHaveAttribute('aria-label', '一二坐在键盘和鼠标前');
    await expect(page.locator('#press-status')).toHaveText('一二按下 A 键');
    await page.keyboard.up('a');
  });
}

test('seated rendering works without native roundRect', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(() => { Reflect.deleteProperty(CanvasRenderingContext2D.prototype, 'roundRect'); });
  const errors: Error[] = [];
  page.on('pageerror', error => errors.push(error));
  await page.goto('/');
  await page.keyboard.down('a');
  await expect(page.locator('#press-status')).toHaveText('一二按下 A 键');
  const alpha = await page.locator('#bear-scene').evaluate((canvas: HTMLCanvasElement) => {
    const ctx = canvas.getContext('2d')!;
    return ctx.getImageData(canvas.width * 0.5, canvas.height * 0.85, 1, 1).data[3];
  });
  expect(alpha).toBe(255);
  expect(errors).toEqual([]);
});

for (const mode of ['pausing', 'hiding the pet', 'hiding the page'] as const) {
  test(`${mode} during sleep entry stops redraws and restores keyboard and mouse input`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await freezeTime(page);
    await desktopMock(page);
    await countSceneDraws(page);
    await page.goto('/');
    const canvas = page.locator('#bear-scene');
    const status = page.locator('#press-status');
    const frameCount = () => page.evaluate(() => window.drawCounts.frames);
    await page.clock.runFor(3_250);
    await page.clock.fastForward(120_001);
    await expect(canvas).toHaveAttribute('aria-label', '一二正在偷偷玩手机');
    await page.clock.runFor(2_000);
    await page.clock.fastForward(360_000);
    await expect(canvas).toHaveAttribute('aria-label', '一二坐在键盘和鼠标前');

    await page.evaluate(mode => {
      if (mode === 'hiding the page') {
        Object.defineProperty(document, 'hidden', { configurable: true, value: true });
        document.dispatchEvent(new Event('visibilitychange'));
      } else {
        window.desktopTest.emit('pet-window-state', { visible: mode === 'pausing', inputEnabled: false });
      }
    }, mode);
    const stoppedAt = await frameCount();
    await page.evaluate(() => {
      window.desktopTest.emit('pet-input', { kind: 'backgroundKey', code: 'KeyA', down: true });
      window.desktopTest.emit('pet-input', { kind: 'mouse', dx: 30, dy: 0 });
    });
    await page.clock.runFor(5_000);
    expect(await frameCount()).toBe(stoppedAt);

    if (mode === 'hiding the pet') {
      await page.evaluate(() => { window.dispatchEvent(new Event('resize')); });
      expect(await frameCount()).toBe(stoppedAt);

      await page.evaluate(() => window.desktopTest.emit('pet-window-state', { visible: true, inputEnabled: false }));
      const shownAt = await frameCount();
      await page.evaluate(() => window.desktopTest.emit('pet-input', { kind: 'backgroundKey', code: 'KeyA', down: true }));
      await page.clock.runFor(32);
      expect(await frameCount()).toBe(shownAt);
    }

    await page.evaluate(mode => {
      if (mode === 'hiding the page') {
        Reflect.deleteProperty(document, 'hidden');
        document.dispatchEvent(new Event('visibilitychange'));
      } else {
        window.desktopTest.emit('pet-window-state', { visible: true, inputEnabled: true });
      }
    }, mode);
    const beforeKey = await frameCount();
    await page.evaluate(() => window.desktopTest.emit('pet-input', { kind: 'backgroundKey', code: 'KeyA', down: true }));
    await expect(status).toHaveText('一二按下 A 键');
    await page.clock.runFor(32);
    expect(await frameCount()).toBeGreaterThan(beforeKey);
    await page.evaluate(() => window.desktopTest.emit('pet-input', { kind: 'backgroundKey', code: 'KeyA', down: false }));
    await expect(status).toHaveText('一二松开 A 键');
    await page.clock.runFor(1_000);

    const beforeMouse = await frameCount();
    await page.clock.runFor(32);
    expect(await frameCount()).toBe(beforeMouse);
    await page.evaluate(() => window.desktopTest.emit('pet-input', { kind: 'mouse', dx: 30, dy: 0 }));
    await page.clock.runFor(32);
    expect(await frameCount()).toBeGreaterThan(beforeMouse);
  });
}

test('quitting from the hidden state can still draw the exit animation', async ({ page }) => {
  await freezeTime(page);
  await desktopMock(page);
  await countSceneDraws(page);
  await page.goto('/');
  await page.clock.runFor(3_250);
  await page.evaluate(() => window.desktopTest.emit('pet-window-state', { visible: false, inputEnabled: false }));
  const hiddenAt = await page.evaluate(() => window.drawCounts.frames);
  await page.evaluate(() => window.desktopTest.emit('pet-exit'));
  await page.clock.runFor(450);
  await expect(page.locator('#bear-scene')).toHaveAttribute('aria-label', '一二正在蹬桌下班');
  expect(await page.evaluate(() => window.drawCounts.frames)).toBeGreaterThan(hiddenAt);
});

test('settled sleep draws at 15 fps, keeps the keyboard cache, and wakes within two frames', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await freezeTime(page);
  await countSceneDraws(page);
  await page.goto('/');
  await page.clock.runFor(3100);
  await page.clock.fastForward(480_001);
  const canvas = page.locator('#bear-scene');
  await expect(canvas).toHaveAttribute('aria-label', '一二正在打瞌睡');
  const beforeEntry = await page.evaluate(() => window.drawCounts.frames);
  await page.clock.runFor(480);
  const duringEntry = await page.evaluate(() => window.drawCounts.frames);
  expect(duringEntry - beforeEntry).toBeGreaterThanOrEqual(24);
  await page.clock.runFor(1_920);
  await page.evaluate(() => { window.drawCounts = { frames: 0, backspace: 0, a: 0 }; });
  await page.clock.runFor(1000);
  const idle = await page.evaluate(() => window.drawCounts);
  expect(idle.frames).toBeGreaterThanOrEqual(14);
  expect(idle.frames).toBeLessThanOrEqual(15);
  expect(idle.backspace).toBe(0);
  expect(idle.a).toBe(0);

  // Jump to a fresh sleep redraw so its next timer cannot satisfy the wake-up check.
  await page.clock.fastForward(80);
  const beforeWake = await page.evaluate(() => window.drawCounts.frames);
  expect(beforeWake).toBe(idle.frames + 1);
  await page.keyboard.down('a');
  await page.clock.runFor(32);
  expect(await page.evaluate(() => window.drawCounts.frames)).toBeGreaterThan(beforeWake);
  await expect(canvas).toHaveAttribute('aria-label', '一二坐在键盘和鼠标前');
  await page.clock.runFor(500);
  const active = await page.evaluate(() => window.drawCounts);
  expect(active.a).toBeGreaterThan(0);
  expect(active.backspace).toBe(0);
  await page.keyboard.up('a');
});

test('mouse grip releases five seconds after the last movement', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await freezeTime(page);
  await desktopMock(page);
  await page.goto('/');
  const canvas = page.locator('#bear-scene');
  await expect(canvas).toHaveAttribute('tabindex', '0');
  const frame = async () => {
    const image = await canvas.evaluate(element => (element as HTMLCanvasElement).toDataURL());
    return createHash('sha256').update(image).digest('hex');
  };
  const move = (dx: number) => page.evaluate(dx => {
    window.desktopTest.emit('pet-input', { kind: 'mouse', dx, dy: 0 });
  }, dx);

  const resting = await frame();
  await move(20);
  const holding = await frame();
  expect(holding).not.toBe(resting);
  await page.clock.runFor(4_000);
  expect(await frame()).toBe(holding);

  await move(20);
  const holdingAfterMove = await frame();
  await page.clock.runFor(4_999);
  await move(0);
  await page.evaluate(() => { window.dispatchEvent(new Event('blur')); });
  expect(await frame()).toBe(holdingAfterMove);

  await page.clock.runFor(1);
  expect(await frame()).not.toBe(holdingAfterMove);
});

for (const source of ['native wheel', 'page wheel'] as const) {
  test(`${source} grips the mouse until five seconds after the last scroll`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await freezeTime(page);
    if (source === 'native wheel') await desktopMock(page);
    await page.goto('/');
    const canvas = page.locator('#bear-scene');
    await expect(canvas).toHaveAttribute('aria-label', /坐在键盘和鼠标前/);
    const frame = () => canvas.evaluate(element => (element as HTMLCanvasElement).toDataURL());
    const scroll = () => page.evaluate(source => {
      if (source === 'native wheel') {
        window.desktopTest.emit('pet-input', { kind: 'mouseWheel' });
      } else {
        window.dispatchEvent(new WheelEvent('wheel', { deltaY: 120 }));
      }
    }, source);

    const resting = await frame();
    await scroll();
    const holding = await frame();
    expect(holding).not.toBe(resting);
    await page.clock.runFor(4_000);
    await scroll();
    await page.clock.runFor(4_999);
    expect(await frame()).toBe(holding);
    await page.clock.runFor(1);
    expect(await frame()).toBe(resting);
  });
}

test('desktop preloads the menu after the scene first draws', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await freezeTime(page);
  await desktopMock(page);
  await page.addInitScript(() => { Reflect.deleteProperty(window, 'requestIdleCallback'); });
  await page.goto('/');
  await expect(page.locator('#bear-scene')).toHaveAttribute('aria-label', '一二正在从键盘后粗现');
  expect(await page.evaluate(() => window.desktopTest.menuPreloads)).toBe(0);
  await page.clock.runFor(32);
  expect(await page.evaluate(() => window.desktopTest.menuPreloads)).toBe(1);
});

test('desktop prefetches the exit sheet after the entrance', async ({ page }) => {
  await freezeTime(page);
  await desktopMock(page);
  await page.addInitScript(() => { Reflect.deleteProperty(window, 'requestIdleCallback'); });
  const requests: string[] = [];
  page.on('request', request => { if (request.url().includes('exit-frames-')) requests.push(request.url()); });
  await page.goto('/');
  await page.clock.runFor(2900);
  expect(requests).toHaveLength(0);
  const prefetch = page.waitForRequest(request => request.url().includes('exit-frames-'));
  await page.clock.runFor(800);
  await prefetch;
  expect(requests).toHaveLength(1);
});

test('exit during cold startup keeps the character visible without the sprite sheet', async ({ page }) => {
  await freezeTime(page);
  await desktopMock(page);
  await page.route('**/exit-frames-*', route => route.abort());
  await page.goto('/');
  await page.evaluate(() => { window.desktopTest.emit('pet-exit'); });
  await page.clock.runFor(450);
  const canvas = page.locator('#bear-scene');
  await expect(canvas).toHaveAttribute('aria-label', '一二正在蹬桌下班');
  const alpha = await canvas.evaluate((canvas: HTMLCanvasElement) => {
    return canvas.getContext('2d')!.getImageData(canvas.width * 0.52, canvas.height * 0.35, 1, 1).data[3];
  });
  expect(alpha).toBeGreaterThan(0);
});

test('failed autostart rolls back and keeps its error across other saves', async ({ page }) => {
  await desktopMock(page);
  await page.goto('/settings.html');
  const autostart = page.getByRole('checkbox', { name: '开机自启动' });
  const status = page.locator('#settings-status');
  await expect(autostart).toBeEnabled();
  await autostart.click();
  await expect(status).toHaveText('更新「开机自启动」失败。');
  await expect(autostart).not.toBeChecked();
  await page.getByRole('checkbox', { name: '按键投影' }).click();
  await expect(status).toHaveText('更新「开机自启动」失败。');
  await page.evaluate(() => { window.desktopTest.autostartAllowed = true; });
  await autostart.check();
  await expect(status).toBeHidden();
});

test('settings shows a deferred write failure and allows retrying the live value', async ({ page }) => {
  await freezeTime(page);
  await desktopMock(page);
  await page.goto('/settings.html');
  const opacity = page.getByRole('slider', { name: '透明度' });
  await expect(opacity).toBeEnabled();
  await page.evaluate(() => { window.desktopTest.writesAllowed = false; });
  await opacity.focus();
  await page.keyboard.press('ArrowLeft');
  await page.clock.runFor(260);
  const retry = page.getByRole('button', { name: '重试保存' });
  await expect(retry).toBeVisible();
  await expect(opacity).toHaveValue('99');
  await retry.click();
  await expect(page.locator('#settings-storage-status')).toHaveText('仍无法保存设置，请稍后重试。');
  await page.evaluate(() => { window.desktopTest.writesAllowed = true; });
  await retry.click();
  await expect(retry).toBeHidden();
  await expect(opacity).toHaveValue('99');
});
