import { describe, it, expect, vi, beforeEach } from 'vitest';
import { markChannelOpened } from '$lib/status/openedChannels';
import {
  chatsState,
  loadChats,
  selectChat,
  setSelectedChat,
  resetChats,
  joinByInput,
  spectateCommunityById,
  requestJoinCommunity,
  createAndOpenChannel,
} from './chatsStore.svelte';
import {
  getChats,
  getContacts,
  getCommunities,
  fetchCommunity,
  spectateCommunity,
  generateJoiningRequestsForSigning,
  signJoinRequestData,
  requestToJoinCommunity,
  normalizeChatId,
  normalizeHex,
  channelIdFromInvite,
  communityIdFromInvite,
} from '$lib/status/messaging';
import { ensPublicKeyOf } from '$lib/status/wallet';
import { createDirect, createGroup, createStatusChannel } from '$lib/chat/api';

// Mocks the messaging API. `communityChannels` and the predicates stay real: they are pure logic,
// and mocking them would only test the mock.
vi.mock('$lib/status/messaging', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/status/messaging')>();
  return {
    ...actual,
    getChats: vi.fn(),
    getContacts: vi.fn(),
    getCommunities: vi.fn(),
    fetchCommunity: vi.fn(),
    spectateCommunity: vi.fn(),
    generateJoiningRequestsForSigning: vi.fn(),
    signJoinRequestData: vi.fn(),
    requestToJoinCommunity: vi.fn(),
    sendContactRequest: vi.fn(),
  };
});

// The domain boundary: contact requests and channel creation go through it.
vi.mock('$lib/chat/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/chat/api')>();
  return {
    ...actual,
    listChannels: vi.fn().mockResolvedValue([]),
    createDirect: vi.fn(),
    createGroup: vi.fn(),
    createStatusChannel: vi.fn(),
    sendMessage: vi.fn(),
    addMembers: vi.fn(),
  };
});

vi.mock('./statusStore.svelte', () => ({
  statusState: { backendRunning: true, publicKey: '0xownkey', chainId: 1 },
}));

// ENS resolution is a network call: the name-to-key lookup is mocked, the
// key handling around it is not.
vi.mock('$lib/status/wallet', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/status/wallet')>();
  return { ...actual, ensPublicKeyOf: vi.fn() };
});

vi.mock('$lib/utils/user', async (importOriginal) => {
  const actual = await importOriginal<typeof import('$lib/utils/user')>();
  return {
    ...actual,
    getDisplayName: (entity: any) =>
      entity.displayName || entity.alias || entity.name || entity.id.slice(0, 8),
  };
});

// chatType values from internal/protocol/chat.go
const TYPE_ONE_TO_ONE = 1;
const TYPE_PUBLIC = 2;
const TYPE_COMMUNITY = 6;

describe('chatsStore', () => {
  beforeEach(() => {
    localStorage.clear();
    resetChats();
    vi.clearAllMocks();
    (getCommunities as any).mockResolvedValue([]);
  });

  it('должен загружать чаты и контакты', async () => {
    const previews = [
      { id: '0x123', name: 'Chat 1', chatType: TYPE_ONE_TO_ONE, lastMessage: { text: 'Hello' }, active: true },
      // Incoming contact request: inactive, but shown so it can be accepted.
      { id: '0x456', name: 'Chat 2', chatType: TYPE_ONE_TO_ONE, lastMessage: { text: 'World', contactRequestState: 1 }, active: false },
    ];
    const contacts = [{ id: '0x123', alias: 'Alice' }];

    (getChats as any).mockResolvedValue(previews);
    (getContacts as any).mockResolvedValue({ result: contacts });

    await loadChats();

    expect(chatsState.items).toHaveLength(2);
    expect(chatsState.contacts).toHaveLength(1);
    expect(chatsState.loaded).toBe(true);
    expect(chatsState.items[0].name).toBe('Alice'); // From the contact
    expect(chatsState.items[1].name).toBe('Chat 2'); // From the chat
  });

  it('не показывает удалённый (неактивный) личный чат без запроса', async () => {
    (getChats as any).mockResolvedValue([
      { id: '0x789', name: 'Старый', chatType: TYPE_ONE_TO_ONE, lastMessage: { text: 'x' }, active: false },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);

    await loadChats();

    expect(chatsState.items.map((c) => c.id)).not.toContain('0x789');
  });

  it('различает личные чаты и публичные каналы по числовому chatType', async () => {
    (getChats as any).mockResolvedValue([
      { id: '0xabc', name: 'DM', chatType: TYPE_ONE_TO_ONE, active: true },
      { id: 'status', name: 'Status', chatType: TYPE_PUBLIC, active: true },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });

    await loadChats();

    expect(chatsState.items.find(c => c.id === '0xabc')?.type).toBe('direct');
    expect(chatsState.items.find(c => c.id === 'status')?.type).toBe('channel');
  });

  it('имя канала: у своего канала — имя сообщества, у чужого — имя канала с названием сообщества', async () => {
    const communities = [
      {
        id: '0xmine',
 name: 'Мой АКК',
        joined: true,
 memberRole: 1,
        chats: { general: { id: 'general', name: 'general', canPost: true, canView: true } },
 categories: {},
      },
      {
        id: '0xlogos',
        name: 'Logos',
 joined: true,
        memberRole: 0,
        chats: {
          intros: { id: 'intros', name: 'intros', canPost: false, canView: true },
          memes: { id: 'memes', name: 'memes', canPost: false, canView: true },
 },
        categories: {},
      },
    ];
    (getChats as any).mockResolvedValue([
      { id: '0xminegeneral', name: 'general', chatType: TYPE_COMMUNITY, active: true, communityId: '0xmine' },
      { id: '0xlogosintros', name: 'intros', chatType: TYPE_COMMUNITY, active: true, communityId: '0xlogos' },
      { id: '0xlogosmemes', name: 'memes', chatType: TYPE_COMMUNITY, active: true, communityId: '0xlogos' },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue(communities);

    markChannelOpened('0xlogosintros');
    markChannelOpened('0xlogosmemes');
    await loadChats();

    const byId = Object.fromEntries(chatsState.items.map((c) => [c.id, c.name]));
    expect(byId['0xminegeneral']).toBe('Мой АКК');
    expect(byId['0xlogosintros']).toBe('intros · Logos');
    expect(byId['0xlogosmemes']).toBe('memes · Logos');
  });

  it('показывает канал сообщества, если он добавлен пользователем', async () => {
    const communities = [
      {
        id: '0xcomm',
        name: 'Test Community',
        joined: true,
        chats: {
          general: { id: 'general', name: 'general', canPost: true, canView: true, categoryID: 'cat-1' },
        },
        categories: { 'cat-1': { id: 'cat-1', name: 'Main' } },
      },
    ];
    (getChats as any).mockResolvedValue([
      { id: '0xdm', name: 'DM', chatType: TYPE_ONE_TO_ONE, active: true },
      // A community channel is listed only when status-go considers it active.
      { id: '0xcommgeneral', name: 'general', chatType: TYPE_COMMUNITY, active: true, communityId: '0xcomm' },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue(communities);

    markChannelOpened('0xcommgeneral');
    await loadChats();

    // A channel id in the response is communityID + channelID, like Chat.id in status-go
    // (community.ChatID).
    const channel = chatsState.items.find(c => c.id === '0xcommgeneral');
    expect(channel).toBeDefined();
    expect(channel?.type).toBe('community');
    expect(channel?.communityId).toBe('0xcomm');
    expect(channel?.communityName).toBe('Test Community');
    expect(channel?.categoryId).toBe('cat-1');

    // The order comes from the status-go preview; check that the channel is listed, not where.
    expect(chatsState.items.map((c) => c.id)).toContain('0xcommgeneral');
  });

  it('не показывает канал сообщества без отметки — список не должен быть списком сообществ', async () => {
    // Spectating a community creates `Chat` rows for ALL its channels, so the mere existence of a
    // chat is not enough: the left panel must keep only 1-1 chats and channels added from the
    // catalog.
    const communities = [
      {
        id: '0xcomm',
        name: 'Test Community',
        joined: true,
        chats: {
          general: { id: 'general', name: 'general', canPost: true, canView: true },
          news: { id: 'news', name: 'news', canPost: true, canView: true },
        },
        categories: {},
      },
    ];
    (getChats as any).mockResolvedValue([
      { id: '0xdm', name: 'DM', chatType: TYPE_ONE_TO_ONE, active: true },
      // Inactive channels (removed via deactivateChat) are not listed.
      { id: '0xcommgeneral', name: 'general', chatType: TYPE_COMMUNITY, active: false },
      { id: '0xcommnews', name: 'news', chatType: TYPE_COMMUNITY, active: false },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue(communities);

    await loadChats();

    expect(chatsState.items.map(c => c.id)).toEqual(['0xdm']);
  });

  it('дополняет канал сообщества последним сообщением из превью', async () => {
    const communities = [
      {
        id: '0xcomm',
        name: 'C',
        joined: true,
        chats: { general: { id: 'general', name: 'general', canPost: true, canView: true } },
        categories: {},
      },
    ];
    (getChats as any).mockResolvedValue([
      {
        id: '0xcommgeneral',
        name: 'general',
        chatType: TYPE_COMMUNITY,
        active: true,
        lastMessage: { text: 'latest' },
        unviewedMessagesCount: 3,
      },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue(communities);

    markChannelOpened('0xcommgeneral');
    await loadChats();

    const channel = chatsState.items.find(c => c.id === '0xcommgeneral');
    expect(channel?.lastMessage).toBe('latest');
    expect(channel?.unreadCount).toBe(3);
    // No duplicate must appear.
    expect(chatsState.items.filter(c => c.id === '0xcommgeneral')).toHaveLength(1);
  });

  it('не падает, если сообщества недоступны', async () => {
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockRejectedValue(new Error('not supported'));

    await loadChats();

    expect(chatsState.loaded).toBe(true);
    expect(chatsState.items).toHaveLength(0);
  });

  it('должен выбирать чат по id', () => {
    chatsState.items = [
      { id: '0x123', name: 'Chat 1' } as any,
      { id: '0x456', name: 'Chat 2' } as any,
    ];

    selectChat('0x456');

    expect(chatsState.selected?.id).toBe('0x456');
    expect(chatsState.selected?.name).toBe('Chat 2');
  });

  it('должен выбирать объект чата напрямую', () => {
    const chat = { id: '0x789', name: 'Chat 3' } as any;
    setSelectedChat(chat);
    expect(chatsState.selected).toEqual(chat);
  });

  it('не должен загружать чаты, если loaded=true и force=false', async () => {
    chatsState.loaded = true;
    await loadChats();
    expect(getChats).not.toHaveBeenCalled();
  });

  it('должен сбрасывать состояние', () => {
    chatsState.items = [{ id: '0x123' } as any];
    chatsState.selected = { id: '0x123' } as any;
    chatsState.communities = [{ id: '0xc' } as any];
    chatsState.loaded = true;

    resetChats();

    expect(chatsState.items).toHaveLength(0);
    expect(chatsState.communities).toHaveLength(0);
    expect(chatsState.selected).toBeNull();
    expect(chatsState.loaded).toBe(false);
  });
});

// ===========================================================================
// JOINING
// ===========================================================================

describe('normalizeChatId / normalizeHex', () => {
  it('принимает имя канала без изменений', () => {
    expect(normalizeChatId('status')).toBe('status');
  });

  it('снимает решётку и пробелы', () => {
    expect(normalizeChatId('  #status  ')).toBe('status');
  });

  it('достаёт имя из ссылки t.me', () => {
    expect(normalizeChatId('https://t.me/status')).toBe('status');
    expect(normalizeChatId('t.me/status')).toBe('status');
    // The link's tail must not leak into the channel name.
    expect(normalizeChatId('https://t.me/status/123?x=1')).toBe('status');
  });

  it('добавляет 0x к идентификатору сообщества', () => {
    expect(normalizeHex('abc123')).toBe('0xabc123');
  });

  it('не дублирует 0x', () => {
    expect(normalizeHex('0xabc123')).toBe('0xabc123');
  });

  it('не трогает пустую строку', () => {
    expect(normalizeHex('   ')).toBe('');
    expect(normalizeChatId('   ')).toBe('');
  });
});

describe('communityIdFromInvite', () => {
  it('декодирует реальную ссылку-приглашение Status', () => {
    // A real link: Base64 after /c/ (not the key!) and base58btc after #. A regular expression
    // that captured the base64 part and cut it at the first '_' would send garbage to
    // fetchCommunity.
    const link =
      'https://status.app/c/G0UAAGR0254sGpC8mYb0UborbMAJSIkEhgPewpWlTiIJf7_6f-agXtfg698vSJIsofpwPiaav4DmYzTTmMbQgA2dPCtjWbkgAw==#zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks';

    expect(communityIdFromInvite(link)).toBe(
      '0x03ddf4c625afcbf7fb9fe189e43b9158b70e8f01fe968e41ae49f258aa9b7d1400'
    );
  });

  it('принимает голый ключ после # без схемы', () => {
    const key = 'zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks';
    expect(communityIdFromInvite(`#${key}`)).toBe(
      '0x03ddf4c625afcbf7fb9fe189e43b9158b70e8f01fe968e41ae49f258aa9b7d1400'
    );
  });

  it('пропускает готовый hex-идентификатор как есть', () => {
    const id = '0x' + 'a'.repeat(64);
    expect(communityIdFromInvite(id)).toBe(id);
    expect(communityIdFromInvite(`https://status.app/c/0x${'a'.repeat(64)}#${id}`)).toBe(id);
  });

  it('возвращает строку как есть, если это не base58 и не hex', () => {
    // Let the backend answer with a clear error instead of losing the input.
    expect(communityIdFromInvite('not-a-key')).toBe('not-a-key');
  });
});

describe('channelIdFromInvite', () => {
  it('достаёт UUID канала из cc-ссылки', () => {
    const link =
      'https://status.app/cc/c42488f6-68cc-455c-a206-a820ecd388d0#zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks';
    expect(channelIdFromInvite(link)).toBe('c42488f6-68cc-455c-a206-a820ecd388d0');
  });

  it('приводит UUID к нижнему регистру', () => {
    const link = 'https://status.app/cc/C42488F6-68CC-455C-A206-A820ECD388D0#zQ3shabc';
    expect(channelIdFromInvite(link)).toBe('c42488f6-68cc-455c-a206-a820ecd388d0');
  });

  it('не находит канал в ссылке на сообщество', () => {
    // /c/ is a whole community; it carries no specific channel.
    expect(channelIdFromInvite('https://status.app/c/G0UA==#zQ3shabc')).toBeNull();
  });

  it('отклоняет cc-ссылку с мусором вместо UUID', () => {
    // This value is used to look the channel up in Community.chats, so garbage must be rejected or
    // the lookup is guaranteed to miss.
    expect(channelIdFromInvite('https://status.app/cc/not-a-uuid#zQ3shabc')).toBeNull();
  });
});

describe('публичные каналы больше не создаются', () => {
  // Public channels cannot be created from the UI: they have no owner and no rights, and no
  // catalog exists, so they can be found only by exact name. The ACC scheme needs a channel whose
  // author can restrict posting, which a public channel does not provide.
  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
  });

  it('отказывает на имя канала и не обращается к бэкенду', async () => {
    const result = await joinByInput('#status');

    expect(result.status).toBe('failed');
    expect(getChats).not.toHaveBeenCalled();
  });

  it('отказывает на любую строку, не похожую на ссылку или 0x-id', async () => {
    const result = await joinByInput('какой-то канал');

    expect(result.status).toBe('failed');
    if (result.status === 'failed') {
      expect(result.error).toContain('ссылку на канал');
      expect(result.error).not.toMatch(/сообществ|community/i);
    }
  });

  it('отклоняет пустой ввод', async () => {
    const result = await joinByInput('   ');
    expect(result.status).toBe('failed');
  });
});

describe('spectateCommunityById', () => {
  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
  });

  it('открывает сообщество для просмотра, а не вступает', async () => {
    (fetchCommunity as any).mockResolvedValue({ id: '0xabc', name: 'Logos' });
    (spectateCommunity as any).mockResolvedValue({});

    const result = await spectateCommunityById('0xabc');

    expect(result).toEqual({ status: 'spectated', name: 'Logos' });
    expect(spectateCommunity).toHaveBeenCalledWith('0xabc');
  });

  it('не падает, если описание ещё не получено', async () => {
    // fetchCommunity with waitForResponse: false may return null, because the id is already known
    // from the catalog and that is no reason to skip spectating.
    (fetchCommunity as any).mockResolvedValue(null);
    (spectateCommunity as any).mockResolvedValue({});

    const result = await spectateCommunityById('0xabc');

    expect(result.status).toBe('spectated');
    expect(spectateCommunity).toHaveBeenCalled();
  });

  it('сообщает об ошибке, не бросая исключение', async () => {
    (fetchCommunity as any).mockResolvedValue(null);
    (spectateCommunity as any).mockRejectedValue(new Error('boom'));

    const result = await spectateCommunityById('0xabc');

    expect(result.status).toBe('failed');
    expect(chatsState.isJoining).toBe(false);
  });
});

describe('requestJoinCommunity', () => {
  const communityId = '0x' + 'a'.repeat(64);

  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
    (fetchCommunity as any).mockResolvedValue({ id: communityId, name: 'Status Inc' });
  });

  it('подписывает адреса и отправляет заявку', async () => {
    (generateJoiningRequestsForSigning as any).mockResolvedValue([
      { data: '0xhash1', account: '0xaddr1' },
      { data: '0xhash2', account: '0xaddr2' },
    ]);
    (signJoinRequestData as any).mockResolvedValue(['0xsig1', '0xsig2']);
    (requestToJoinCommunity as any).mockResolvedValue({});

    const result = await requestJoinCommunity(
      communityId,
      { addressesToReveal: ['0xaddr1', '0xaddr2'], airdropAddress: '0xaddr1' },
      'secret'
    );

    // Even for an open community the result is first a "request": acceptance arrives asynchronously
    // via a signal, and claiming "joined" would be a lie.
    expect(result).toEqual({ status: 'requested', name: 'Status Inc' });
    expect(generateJoiningRequestsForSigning).toHaveBeenCalledWith('0xownkey',
      communityId,
      ['0xaddr1', '0xaddr2']
    );
    expect(signJoinRequestData).toHaveBeenCalledWith([
        { data: '0xhash1', account: '0xaddr1' },
        { data: '0xhash2', account: '0xaddr2' },
      ],
      'secret'
    );
    expect(requestToJoinCommunity).toHaveBeenCalledWith(communityId,
      ['0xaddr1', '0xaddr2'],
      ['0xsig1', '0xsig2'],
      '0xaddr1'
    );
  });

  it('требует хотя бы один адрес', async () => {
    const result = await requestJoinCommunity(
      communityId,
      { addressesToReveal: [], airdropAddress: '' },
      'secret'
    );

    expect(result.status).toBe('failed');
    expect(requestToJoinCommunity).not.toHaveBeenCalled();
  });

  it('отказывает, если ни один адрес нельзя подписать', async () => {
    // personal.SignParams skips chat and watch-only accounts, so the answer may be empty.
    (generateJoiningRequestsForSigning as any).mockResolvedValue([]);

    const result = await requestJoinCommunity(
      communityId,
      { addressesToReveal: ['0xwatch'], airdropAddress: '0xwatch' },
      'secret'
    );

    expect(result.status).toBe('failed');
    expect(signJoinRequestData).not.toHaveBeenCalled();
    expect(requestToJoinCommunity).not.toHaveBeenCalled();
  });

  it('отказывает, если число подписей не совпало с числом адресов', async () => {
    (generateJoiningRequestsForSigning as any).mockResolvedValue([
      { data: '0xhash1', account: '0xaddr1' },
    ]);
    (signJoinRequestData as any).mockResolvedValue([]);

    const result = await requestJoinCommunity(
      communityId,
      { addressesToReveal: ['0xaddr1'], airdropAddress: '0xaddr1' },
      'secret'
    );

    expect(result.status).toBe('failed');
    expect(requestToJoinCommunity).not.toHaveBeenCalled();
  });

  it('подставляет подписываемый адрес, если выбранный нельзя подписать', async () => {
    // airdropAddress must be inside addressesToReveal, or RequestToJoinCommunity.Validate answers
    // ErrRequestToJoinNoAirdropAddressAmongAddressesToReveal.
    (generateJoiningRequestsForSigning as any).mockResolvedValue([
      { data: '0xhash1', account: '0xaddr1' },
    ]);
    (signJoinRequestData as any).mockResolvedValue(['0xsig1']);
    (requestToJoinCommunity as any).mockResolvedValue({});

    await requestJoinCommunity(
      communityId,
      { addressesToReveal: ['0xaddr1', '0xwatch'], airdropAddress: '0xwatch' },
      'secret'
    );

    expect(requestToJoinCommunity).toHaveBeenCalledWith(communityId,
      ['0xaddr1'],
      ['0xsig1'],
      '0xaddr1'
    );
  });
});

describe('joinByInput', () => {
  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
    (fetchCommunity as any).mockResolvedValue(null);
    (spectateCommunity as any).mockResolvedValue({});
  });

  it('не создаёт публичный канал по имени', async () => {
    // Public channels are excluded from connecting: they have no owner or rights and no catalog
    // exists, so they can be found only by exact name.
    const result = await joinByInput('#status');
    expect(result.status).toBe('failed');
    expect(spectateCommunity).not.toHaveBeenCalled();
  });

  it('ведёт hex-идентификатор в spectateCommunity', async () => {
    // For a community the entry action is spectating, not joining: joining needs address choices
    // and a password and starts from the preview screen.
    const hex = '0x' + 'a'.repeat(64);
    const result = await joinByInput(hex);
    expect(result.status).toBe('spectated');
    expect(spectateCommunity).toHaveBeenCalledWith(hex);
  });

  it('достаёт идентификатор из короткой ссылки-приглашения', async () => {
    // Format status.app/c#<key>: no base64 part after /c/.
    const id = 'zQ3shabc';
    await joinByInput(`https://status.app/c#${id}`);
    expect(spectateCommunity).toHaveBeenCalledWith(id);
  });

  it('ведёт полную ссылку-приглашение в spectateCommunity с раскодированным id', async () => {
    const link =
      'https://status.app/c/G0UAAGR0254sGpC8mYb0UborbMAJSIkEhgPewpWlTiIJf7_6f-agXtfg698vSJIsofpwPiaav4DmYzTTmMbQgA2dPCtjWbkgAw==#zQ3shuaXi1bQ6iVowkgm6eUtt5PPToUUpifePDvereeupioks';
    await joinByInput(link);
    expect(spectateCommunity).toHaveBeenCalledWith('0x03ddf4c625afcbf7fb9fe189e43b9158b70e8f01fe968e41ae49f258aa9b7d1400'
    );
  });
});

describe('joinByInput: приглашения от контакта и канала', () => {
  const KEY = 'zQ3shsyGaQFGsrT1Q32C7UgwWe6FVcvb6g4HeXFFuiLu2Pn5s';
  const CONTACT_LINK = `https://status.app/u/CwSACgcKBVRFU1QxAw==#${KEY}`;

  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
    (fetchCommunity as any).mockResolvedValue(null);
    (spectateCommunity as any).mockResolvedValue({});
    (createDirect as any).mockResolvedValue({});
  });

  it.each([
    ['голый ключ', KEY],
    ['ключ с #', `#${KEY}`],
    ['подпись и #', `clean invite: #${KEY}`],
    ['подпись и ключ', `Invite: ${KEY}`],
    ['полная ссылка SIM', `Privacy first! Join me on Status. ${CONTACT_LINK}`],
    ['полная ссылка', CONTACT_LINK],
  ])('%s — отправляет заявку контакту', async (_name, input) => {
    const result = await joinByInput(input);
    expect(result.status).toBe('contact');
    expect(createDirect).toHaveBeenCalledTimes(1);
    // The store passes the key as it is; the Rust adapter converts it to
    // multibase for status-go (covered in chat/status.rs).
    const [sentId] = (createDirect as any).mock.calls[0];
    expect(sentId).toBe(communityIdFromInvite(`#${KEY}`));
    expect(sentId).toMatch(/^0x[0-9a-fA-F]{66}$/);
  });

  it('ссылка на канал не уходит в заявку контакту', async () => {
    await joinByInput('https://status.app/cc/11923aa7-3b7a-41db-bf56-55e1d0cf4be2#' + KEY);
    expect(createDirect).not.toHaveBeenCalled();
  });

  it('текст без ключа и ссылки — понятная ошибка', async () => {
    const result = await joinByInput('привет, как дела');
    expect(result.status).toBe('failed');
    expect(createDirect).not.toHaveBeenCalled();
  });
});

describe('joinByInput: имя .stateofus.eth', () => {
  // The real key of stauri.stateofus.eth; Y ends in 0x3f, so the compressed
  // prefix is 03.
  const X = '98c24f13509037c1b0c236da7e7304463121130d455221fa17653da8c96cf837';
  const Y = '0393f38a2abc5430d4f1d5be0b409d55c83fda618dcdaa65903a311edad2a33f';

  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (createDirect as any).mockResolvedValue({});
    (ensPublicKeyOf as any).mockResolvedValue(`0x04${X}${Y}`);
  });

  it.each([
    ['полное имя', 'stauri.stateofus.eth', 'stauri.stateofus.eth'],
    ['голое имя', 'stauri', 'stauri.stateofus.eth'],
  ])('%s — заявка по чат-ключу из записи', async (_label, input, expectedName) => {
    const result = await joinByInput(input);
    expect(result.status).toBe('contact');
    expect(ensPublicKeyOf).toHaveBeenCalledWith(1, expectedName);
    const [sentId] = (createDirect as any).mock.calls[0];
    // The uncompressed 0x04 key is compressed: odd Y gives the 03 prefix.
    expect(sentId).toBe(`0x03${X}`);
  });

  it('имя без записи ключа — ошибка, запрос не отправлен', async () => {
    (ensPublicKeyOf as any).mockResolvedValue('');
    const result = await joinByInput('stauri.stateofus.eth');
    expect(result.status).toBe('failed');
    expect(createDirect).not.toHaveBeenCalled();
  });
});

describe('ожидающая заявка: статус контакта важнее превью чата', () => {
  const CID = '0x04' + 'b'.repeat(128);

  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getCommunities as any).mockResolvedValue([]);
    (fetchCommunity as any).mockResolvedValue(null);
  });

  it('принятый контакт не остаётся ожидающим, даже если превью ещё старое', async () => {
    // Preview after Accept: active=false and contactRequestState=1 are stale.
    (getChats as any).mockResolvedValue([
      { id: CID, name: 'Stauri User', active: false, chatType: TYPE_ONE_TO_ONE,
        lastMessage: { contactRequestState: 1, text: 'Hi', timestamp: 1 }, unviewedMessagesCount: 0 },
    ]);
    (getContacts as any).mockResolvedValue({
      result: [{ id: CID, displayName: 'Stauri User', contactRequestLocalState: 2, contactRequestRemoteState: 3, mutual: true }],
    });
    await loadChats(true);
    const item = chatsState.items.find((c) => c.id === CID);
    expect(item).toBeDefined();
    expect(item!.isPendingRequest).toBe(false);
  });

  it('неприятый входящий по-прежнему ожидающий', async () => {
    (getChats as any).mockResolvedValue([
      { id: CID, name: 'Stauri User', active: false, chatType: TYPE_ONE_TO_ONE,
        lastMessage: { contactRequestState: 1, text: 'Hi', timestamp: 1 }, unviewedMessagesCount: 0 },
    ]);
    (getContacts as any).mockResolvedValue({
      result: [{ id: CID, displayName: 'Stauri User', contactRequestLocalState: 0, contactRequestRemoteState: 3, mutual: false }],
    });
    await loadChats(true);
    const item = chatsState.items.find((c) => c.id === CID);
    expect(item!.isPendingRequest).toBe(true);
  });

  it('свой отправленный запрос не предлагает принять: контакт уже помечен как «отправлено»', async () => {
    (getChats as any).mockResolvedValue([
      { id: CID, name: 'Stauri User', active: false, chatType: TYPE_ONE_TO_ONE,
        lastMessage: { contactRequestState: 1, text: 'Hi', timestamp: 1 }, unviewedMessagesCount: 0 },
    ]);
    (getContacts as any).mockResolvedValue({
      result: [{ id: CID, displayName: 'Stauri User', contactRequestLocalState: 2, contactRequestRemoteState: 0 }],
    });
    await loadChats(true);
    const item = chatsState.items.find((c) => c.id === CID);
    expect(item).toBeDefined();
    expect(item!.isPendingRequest).toBe(false);
    expect(item!.isRequestSent).toBe(true);
  });

  it('свой запрос без записи контакта распознаётся по автору сообщения', async () => {
    (getChats as any).mockResolvedValue([
      { id: CID, name: 'Stauri User', active: false, chatType: TYPE_ONE_TO_ONE,
        lastMessage: { contactRequestState: 1, text: 'Hi', timestamp: 1, from: '0xownkey' }, unviewedMessagesCount: 0 },
    ]);
    (getContacts as any).mockResolvedValue({ result: [] });
    await loadChats(true);
    const item = chatsState.items.find((c) => c.id === CID);
    expect(item).toBeDefined();
    expect(item!.isPendingRequest).toBe(false);
    expect(item!.isRequestSent).toBe(true);
  });
});

describe('createAndOpenChannel: доменные команды', () => {
  beforeEach(() => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
  });

  it('Logos: группа с именем, описанием и участниками', async () => {
    const member = 'ab'.repeat(32);
    (createGroup as any).mockResolvedValue({
      id: 'convo-1', backend: 'logos', kind: 'group', title: 'Team', description: 'Desc',
      members: [], live: true, history_only: false, active: true, muted: false,
      unread_count: 0, community_id: null,
    });
    const res = await createAndOpenChannel({
      name: ' Team ', description: ' Desc ', kind: 'news', format: 'logos',
      members: [` ${member} `, ''],
    });
    expect(res.ok).toBe(true);
    expect(createGroup).toHaveBeenCalledWith('Team', 'Desc', [member]);
    expect(createStatusChannel).not.toHaveBeenCalled();
    expect(chatsState.selected?.id).toBe('convo-1');
    expect(chatsState.selected?.backend).toBe('logos');
  });

  it('Logos: неверный адрес участника отклоняется до вызова', async () => {
    const res = await createAndOpenChannel({
      name: 'Team', description: '', kind: 'news', format: 'logos', members: ['not-an-address'],
    });
    expect(res.ok).toBe(false);
    expect(res.error).toMatch(/64/);
    expect(createGroup).not.toHaveBeenCalled();
  });

  it('Logos: пустое имя отклоняется', async () => {
    const res = await createAndOpenChannel({
      name: '  ', description: '', kind: 'news', format: 'logos',
    });
    expect(res.ok).toBe(false);
    expect(createGroup).not.toHaveBeenCalled();
  });

  it('Status: канал AKK создаётся доменной командой', async () => {
    (createStatusChannel as any).mockResolvedValue({
      id: '0xcommchan', backend: 'status', kind: 'group', title: 'News', description: 'd',
      members: [], live: true, history_only: false, active: true, muted: false,
      unread_count: 0, community_id: '0xcomm',
    });
    const res = await createAndOpenChannel({
      name: 'News', description: 'Daily', kind: 'request', format: 'status',
    });
    expect(res.ok).toBe(true);
    expect(createStatusChannel).toHaveBeenCalledWith('News', 'Daily', 'request');
    expect(createGroup).not.toHaveBeenCalled();
  });
});

describe('joinByInput: адрес Logos', () => {
  it('открывает чат 1:1 в новом формате', async () => {
    resetChats();
    vi.clearAllMocks();
    (getChats as any).mockResolvedValue([]);
    (getContacts as any).mockResolvedValue({ result: [] });
    (getCommunities as any).mockResolvedValue([]);
    const peer = 'cd'.repeat(32);
    (createDirect as any).mockResolvedValue({
      id: 'convo-direct', backend: 'logos', kind: 'direct', title: '', description: '',
      members: [peer], live: true, history_only: false, active: true, muted: false,
      unread_count: 0, community_id: null,
    });
    const res = await joinByInput(peer);
    expect(res.status).toBe('opened');
    expect(createDirect).toHaveBeenCalledWith(peer);
    expect(chatsState.selected?.id).toBe('convo-direct');
  });
});
