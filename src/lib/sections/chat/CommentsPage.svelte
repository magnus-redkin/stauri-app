<script lang="ts">
  import { i18n } from '$lib/i18n';
  import { ScrollArea } from '$lib/components/ui/scroll-area/index.js';
  import { sendComment } from '$lib/status/akk';
  import { statusState } from '$lib/stores/statusStore.svelte';
  import { chatsState } from '$lib/stores/chatsStore.svelte';
  import { formatMessageText } from '$lib/utils/user';
  import { formatError } from '$lib/utils/errors';
  import { error } from '$lib/utils/log';
  import { autoGrow } from '$lib/utils/autoGrow';
  import { PENDING_ID_PREFIX } from '$lib/utils/messageActions';

  /**
   * The post this screen is open for, plus its replies.
   *
   * `replies` arrive already filtered by the parent, so this screen only renders
   * them and sends new ones.
   */
  let {
    post,
    replies,
    onBack,
    onSent,
    canWrite,
    authorNameOf,
    onMenu,
    editing = null,
    onSaveEdit,
    onCancelEdit,
  }: {
    post: any;
    replies: any[];
    onBack: () => void;
    onSent: (sent: any) => void;
    canWrite: boolean;
    authorNameOf: (msg: any) => string;
    /** Opens the message menu: at the pointer, or under the "⋯" button. */
    onMenu?: (e: MouseEvent, msg: any, fromButton: boolean) => void;
    /** A comment being edited here; its text goes into this screen's field. */
    editing?: any | null;
    /** Saves the edit; resolves `false` when it failed and the text should stay. */
    onSaveEdit?: (msg: any, text: string) => Promise<boolean>;
    onCancelEdit?: () => void;
  } = $props();

  let text = $state('');
  let isSending = $state(false);
  let field = $state<HTMLTextAreaElement | null>(null);

  // An edit started from the menu fills this screen's field.
  $effect(() => {
    const msg = editing;
    if (!msg) return;
    text = msg.text ?? '';
    queueMicrotask(() => {
      field?.focus();
      field?.setSelectionRange(text.length, text.length);
    });
  });

  function cancelEdit() {
    text = '';
    onCancelEdit?.();
  }

  async function send() {
    if (editing && onSaveEdit) {
      const body = text;
      if (!body.trim()) return;
      text = '';
      if (!(await onSaveEdit(editing, body))) text = body;
      return;
    }
    const chat = chatsState.selected;
    if (!text.trim() || !chat || !statusState.backendRunning || isSending) return;
    isSending = true;
    const body = text;
    try {
      const res = await sendComment(chat.id, chat.communityId || '', post.id, body);
      const sent = (res as any)?.result?.messages?.find(
        (m: any) => m.text === body && m.responseTo === post.id
      );
      onSent(
        sent ?? {
          id: `${PENDING_ID_PREFIX}${Date.now()}`,
          text: body,
          responseTo: post.id,
          from: statusState.publicKey || 'me',
          outgoingStatus: 'sending',
        }
      );
      text = '';
    } catch (e) {
      error('[comments] send failed', e);
      statusState.errorMsg = formatError(e);
    } finally {
      isSending = false;
    }
  }
</script>

<div class="h-full flex flex-col bg-card">
  <div class="p-4 border-b border-border flex items-center gap-3">
    <button onclick={onBack} class="text-sm text-muted-foreground hover:text-foreground" aria-label={i18n.t('Back')}>
      ←
    </button>
    <span class="font-bold text-primary truncate">{chatsState.selected?.name}</span>
  </div>

  <ScrollArea class="flex-1 min-h-0">
    <div class="p-4 space-y-4">
      <!-- The source post is shown as text only. -->
      <div class="text-sm">
        <div class="font-bold">{authorNameOf(post)}</div>
        <div class="whitespace-pre-wrap break-words">{formatMessageText(post.text, chatsState.contacts)}</div>
      </div>

      <div class="space-y-3 border-t border-border pt-3">
        {#if replies.length === 0}
   <p class="text-muted-foreground text-sm italic">{i18n.t('No comments yet')}</p>
        {:else}
   {#each replies as reply (reply.id)}
     <!-- Right click opens the message menu; the "⋯" button is its keyboard- and touch-reachable twin. -->
     <!-- svelte-ignore a11y_no_static_element_interactions -->
     <div
       class="group text-sm rounded-md {editing?.id === reply.id ? 'ring-2 ring-primary/60' : ''}"
       oncontextmenu={(e) => onMenu?.(e, reply, false)}
     >
       <div class="flex items-start justify-between gap-2">
         <div class="font-bold">{authorNameOf(reply)}</div>
         {#if onMenu}
           <button
             onclick={(e) => onMenu(e, reply, true)}
             class="px-1 leading-none text-xs text-muted-foreground hover:text-foreground md:opacity-0 md:group-hover:opacity-100 md:focus:opacity-100"
             aria-label={i18n.t('Message actions')}
             aria-haspopup="menu"
           >
             ⋯
           </button>
         {/if}
       </div>
       <div class="whitespace-pre-wrap break-words">{formatMessageText(reply.text, chatsState.contacts)}</div>
       {#if Number(reply.editedAt) > 0}
         <div class="mt-0.5 text-[0.625rem] text-muted-foreground">{i18n.t('edited')}</div>
       {/if}
     </div>
          {/each}
        {/if}
      </div>
    </div>
  </ScrollArea>

  {#if canWrite}
    <div class="border-t border-border">
      {#if editing}
        <div class="flex items-center gap-2 px-4 pt-2 text-xs text-muted-foreground">
          <span class="shrink-0 font-medium text-primary">{i18n.t('Editing')}</span>
          <span class="min-w-0 flex-1 truncate">{editing.text}</span>
          <button onclick={cancelEdit} class="shrink-0 hover:text-foreground" aria-label={i18n.t('Cancel editing')}>✕</button>
        </div>
      {/if}
      <div class="p-4 flex items-end gap-2">
        <textarea
          bind:this={field}
          bind:value={text}
          use:autoGrow={text}
          rows="1"
          placeholder={i18n.t('Write a comment...')}
          onkeydown={(e) => {
            if (e.key === 'Escape' && editing) {
              e.preventDefault();
              cancelEdit();
            } else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
              e.preventDefault();
              send();
            }
          }}
          class="flex-1 resize-none px-3 py-2 border border-input rounded-md bg-background text-foreground text-sm leading-5 focus:outline-none focus:ring-2 focus:ring-ring"
        ></textarea>
        <button onclick={send} disabled={isSending} class="px-4 py-2 bg-primary text-primary-foreground rounded-md text-sm font-medium disabled:opacity-50">
          {editing ? i18n.t('Save') : i18n.t('Send')}
        </button>
      </div>
    </div>
  {/if}
</div>
