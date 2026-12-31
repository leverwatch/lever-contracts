// One round of an exit watcher, on testnet unless `network` says otherwise: raise or take back this watcher's alarm for
// each pool, then send every order that can be sent now. Its key can do nothing else: it holds no
// one's money, and an order pays only its owner and the tip its owner signed.
import { exitTools, hex, unhex } from "./exit-run.mjs";

/** `key` is the watcher's own account; `alarms: false` only sends orders, as a stranger would. */
export async function watchOnce(S, { exit, pools, key, alarms = true, network }, say = () => {}) {
  const t = exitTools(S, exit, network);
  const { address, bytes, invoke, run, read } = t;
  const done = { raised: 0, cleared: 0, sent: 0, failed: 0 };
  // one bad pool or order must not stop the others
  const attempt = async (what, work) => {
    try {
      return await work();
    } catch (e) {
      done.failed += 1;
      say(`${what}: ${String(e.message || e).split("\n")[0]}`);
      return null;
    }
  };
  for (const pool of pools) {
    if (alarms) {
      await attempt(`${pool} alarm`, async () => {
        const { waiting } = await t.waitingCode(pool);
        const standing = S.scValToNative(await read(key, exit, "alarm", [address(key), address(pool)]));
        const about = standing && hex(standing.waiting);
        if (waiting && about !== waiting) {
          const { hash } = await run(key, invoke(exit, "raise", [address(key), address(pool), bytes(unhex(waiting))]));
          done.raised += 1;
          say(`${pool}: new code ${waiting.slice(0, 8)} is waiting, alarm raised in ${hash}`);
        } else if (!waiting && standing) {
          const { hash } = await run(key, invoke(exit, "clear", [address(key), address(pool)]));
          done.cleared += 1;
          say(`${pool}: nothing is waiting any more, alarm taken back in ${hash}`);
        } else say(`${pool}: ${waiting ? "alarm already raised" : "no new code waiting"}`);
      });
    }
    const orders = (await attempt(`${pool} orders`, () => t.ordersFor(key, pool))) || [];
    for (const { n, order, approval } of orders) {
      const op = t.sendOrder(order, approval, key);
      // no alarm yet, sent already, cancelled, or the pool runs other code by now
      const closed = async () => Boolean((await t.prepare(key, op)).refused);
      await attempt(`${pool} order ${n}`, async () => {
        if (await closed()) return;
        try {
          const { hash } = await run(key, op);
          done.sent += 1;
          say(`${pool}: order ${n} sent in ${hash}`);
        } catch (e) {
          // another watcher may have sent it first, and then nothing went wrong
          if (!(await closed())) throw e;
          say(`${pool}: order ${n} was sent by someone else`);
        }
      });
    }
  }
  return done;
}
