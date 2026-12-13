/**
 * Sends camera bubble wishes to the app one at a time. Opening a camera can
 * take a few seconds, so while one call runs only the newest wish waits;
 * a wish equal to the last one sent is skipped.
 */
export type BubbleQueue<T> = {
  /** Asks for `value` (null hides the bubble). Resolves once the queue is idle. */
  push: (value: T | null) => Promise<void>;
};

export function bubbleQueue<T>(send: (value: T | null) => Promise<void>, onError: (message: string) => void): BubbleQueue<T> {
  let sent: string | undefined;
  let pending: { value: T | null } | null = null;
  let idle: Promise<void> = Promise.resolve();
  let running = false;

  const drain = async () => {
    running = true;
    while (pending) {
      const { value } = pending;
      pending = null;
      const key = JSON.stringify(value);
      if (key === sent) continue;
      // Remember even a failed wish, so a camera that can't open isn't retried
      // in a loop; switching the camera off and on again tries once more.
      sent = key;
      try {
        await send(value);
      } catch (e) {
        if (value !== null) onError(e instanceof Error ? e.message : String(e));
      }
    }
    running = false;
  };

  return {
    push(value) {
      pending = { value };
      if (!running) idle = drain();
      return idle;
    },
  };
}
