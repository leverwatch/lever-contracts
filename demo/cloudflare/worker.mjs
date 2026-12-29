// The Cloudflare watcher of Lever Exit: one round of exit-watch.mjs each time the schedule in
// wrangler.jsonc fires. It has no web address. Its key is the Worker's own WATCHER_KEY.
import * as S from "@stellar/stellar-sdk";
import { watchOnce } from "../exit-watch.mjs";
import deployed from "../../deployments/testnet-exit.json";
import { pools } from "../../deployments/testnet-exit-pools.json";

export default {
  async scheduled(event, env) {
    const key = S.Keypair.fromSecret(env.WATCHER_KEY);
    const done = await watchOnce(S, { exit: deployed.exit, pools, key }, (line) => console.log(line));
    console.log(JSON.stringify(done));
  },
};
