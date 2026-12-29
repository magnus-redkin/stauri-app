import { describe, it, expect, vi, beforeEach } from 'vitest';
import { startLogos, closeLogos, refreshLogosStatus, logosInfo } from './client';
import { invoke } from '@tauri-apps/api/core';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const INFO = {
  address: '0xaddr',
  installation: 'inst',
  preset: 'logos.test',
  profile_dir: '/data/logos/mainnet/key',
};

describe('logos client boundary', () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await closeLogos();
    vi.clearAllMocks();
  });

  it('открывает клиент с паролем профиля и запоминает адрес', async () => {
    (invoke as any).mockResolvedValue(INFO);

    await startLogos('Passw0rd!');

    expect(invoke).toHaveBeenCalledWith('logos_open', { password: 'Passw0rd!' });
    expect(logosInfo()).toEqual(INFO);
  });

  it('не бросает ошибку открытия, оставляя формат Status рабочим', async () => {
    (invoke as any).mockRejectedValue(new Error('node could not start'));

    await expect(startLogos('Passw0rd!')).resolves.toBeUndefined();
    expect(logosInfo()).toBeNull();
  });

  it('не вызывает backend без пароля', async () => {
    await startLogos('');

    expect(invoke).not.toHaveBeenCalled();
  });

  it('закрывает клиент и очищает состояние', async () => {
    (invoke as any).mockResolvedValue(INFO);
    await startLogos('Passw0rd!');
    (invoke as any).mockResolvedValue(undefined);

    await closeLogos();

    expect(invoke).toHaveBeenCalledWith('logos_close');
    expect(logosInfo()).toBeNull();
  });

  it('читает статус у backend', async () => {
    (invoke as any).mockResolvedValue(INFO);
    expect(await refreshLogosStatus()).toEqual(INFO);

    (invoke as any).mockResolvedValue(null);
    expect(await refreshLogosStatus()).toBeNull();
  });
});
