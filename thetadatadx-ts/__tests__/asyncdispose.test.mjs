// `await using session = await client.streaming(callback)` lifecycle
// tests. Pins the contract that the wrapper:
//   * exists on the package's CJS entry point
//   * defines a `Symbol.asyncDispose` slot
//   * pairs `stopStreaming()` + `awaitDrain(20000)` on dispose
//   * fires `console.warn` when `awaitDrain` returns `false`
//   * proxies subscription methods to the underlying `Client`
//     via the `Proxy` SSOT path
//
// Runs without a live FPSS handshake by stubbing the `Client`
// instance the wrapper drives. The native binding is loaded only to
// verify the static factory shape; the streaming lifecycle itself is
// exercised against an in-memory mock so the test stays unit-scoped
// and stable across CI runs without credentials.
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

const wrapperImportPath = '../streaming-session.js';

// CI build step is mandatory before `npm test`; fail loud if the wrapper
// (which depends on the napi addon) cannot be loaded so a broken build
// does not appear green.
let mod;
try {
  const imported = await import(wrapperImportPath);
  // CJS modules show up under `default` when imported from ESM in
  // Node's interop layer; the wrapper sets `module.exports = {...}`
  // so we get the namespace via `default`.
  mod = imported.default ?? imported;
} catch {
  console.error('FAIL: native addon not built; run `npm run build` first');
  process.exit(1);
}

describe('streaming-session wrapper', () => {
  it('exports StreamingSession constructor', () => {
    assert.equal(typeof mod.StreamingSession, 'function');
    assert.equal(typeof mod.Client, 'function');
    // streaming() is monkey-patched onto the prototype on require.
    assert.equal(typeof mod.Client.prototype.streaming, 'function');
  });

  it('Symbol.asyncDispose pairs stopStreaming with awaitDrain', async () => {
    const calls = [];
    // The unified client's streaming surface lives on the `client.stream`
    // sub-namespace view, so the session resolves these through `_client.stream`.
    const fakeClient = {
      stream: {
        stopStreaming() { calls.push('stopStreaming'); },
        async awaitDrain(timeoutMs) {
          calls.push(['awaitDrain', timeoutMs]);
          return true;
        },
        subscribe(sub) { calls.push(['subscribe', sub]); },
      },
    };
    const session = new mod.StreamingSession(fakeClient);

    // Proxy SSOT: `subscribe(sub)` proxies through to the wrapped client.
    const fakeSub = { kind: 'quote', isFull: false };
    session.subscribe(fakeSub);
    assert.deepEqual(calls.shift(), ['subscribe', fakeSub]);

    // asyncDispose should call stop then awaitDrain in that order.
    await session[Symbol.asyncDispose]();
    assert.deepEqual(calls, ['stopStreaming', ['awaitDrain', 20000]]);
  });

  it('warns to console when awaitDrain returns false', async () => {
    const fakeClient = {
      stream: {
        stopStreaming() {},
        async awaitDrain() { return false; },
      },
    };
    const session = new mod.StreamingSession(fakeClient);

    const originalWarn = console.warn;
    const warned = [];
    console.warn = (msg) => warned.push(msg);
    try {
      await session[Symbol.asyncDispose]();
    } finally {
      console.warn = originalWarn;
    }
    assert.equal(warned.length, 1, 'console.warn should fire exactly once on drain timeout');
    assert.match(warned[0], /drain timed out/, 'warning text should mention drain timeout');
    assert.match(warned[0], /20000ms/, 'warning text should include the 20000ms timeout');
  });

  // A closed client throws on the `stream` getter ("client is closed"); the
  // session's disposer treats that as no streaming surface, while forwarding a
  // streaming method through the session raises the public typed error.
  function closedClient() {
    return {
      get stream() { throw new Error('client is closed'); },
      someOwnMethod() { return 'ok'; },
    };
  }

  it('Symbol.asyncDispose is a no-op on a closed client', async () => {
    const session = new mod.StreamingSession(closedClient());
    await assert.doesNotReject(() => session[Symbol.asyncDispose]());
  });

  it('proxy traps do not throw when the client is closed', () => {
    const session = new mod.StreamingSession(closedClient());
    // `has` trap: `in` must not throw and still resolves client-own members.
    assert.equal('someOwnMethod' in session, true);
    assert.equal('nonexistent' in session, false);
    // `get` trap: reading a client-own method must not throw and must forward.
    assert.equal(typeof session.someOwnMethod, 'function');
    assert.equal(session.someOwnMethod(), 'ok');
    assert.throws(
      () => session.subscribe,
      (err) => err instanceof mod.StreamError && /client is closed/.test(err.message),
      'missing streaming methods on a closed client must not become TypeError',
    );
  });

  it('Symbol.asyncDispose tears down a standalone StreamingClient (no .stream view)', async () => {
    const calls = [];
    // The standalone StreamingClient has NO `.stream` sub-view; its lifecycle
    // methods live directly on the client. Before the `streamSurface` fix the
    // disposer resolved the surface via `client.stream` (undefined for a
    // standalone client) and silently tore nothing down, leaking the live
    // stream while `await using` reported a clean scope exit.
    const standalone = {
      stopStreaming() { calls.push('stopStreaming'); },
      async awaitDrain(timeoutMs) {
        calls.push(['awaitDrain', timeoutMs]);
        return true;
      },
    };
    const session = new mod.StreamingSession(standalone);
    await session[Symbol.asyncDispose]();
    assert.deepEqual(
      calls,
      ['stopStreaming', ['awaitDrain', 20000]],
      'a session over a standalone client must stop + drain, not no-op',
    );
  });

  it('exposes streaming() and dispose symbols on the standalone StreamingClient', () => {
    assert.equal(typeof mod.StreamingClient, 'function');
    // streaming() factory + `using` / `await using` symbols are monkey-patched
    // onto the standalone client prototype on require, mirroring the unified
    // Client, so `await using s = await streamingClient.streaming(cb)` works.
    assert.equal(typeof mod.StreamingClient.prototype.streaming, 'function');
    assert.equal(typeof mod.StreamingClient.prototype[Symbol.dispose], 'function');
    assert.equal(typeof mod.StreamingClient.prototype[Symbol.asyncDispose], 'function');
  });

  it('Proxy forwards arbitrary method calls to the underlying client', () => {
    // Method that does NOT exist on StreamingSession itself but should
    // proxy through to the client. This is the SSOT property: adding a new
    // method to the napi binding makes it reachable on the session
    // automatically without a wrapper-side mirror.
    const fakeClient = {
      stream: {
        stopStreaming() {},
        async awaitDrain() { return true; },
        activeSubscriptions() { return [{ kind: 'Trade', contract: 'AAPL' }]; },
        droppedEventCount() { return 42n; },
      },
    };
    const session = new mod.StreamingSession(fakeClient);
    assert.deepEqual(session.activeSubscriptions(), [{ kind: 'Trade', contract: 'AAPL' }]);
    assert.equal(session.droppedEventCount(), 42n);
  });
});
