/** Random Agent: a random legal action each round. Run: node examples/random.ts --port 9011 */
import { Board, DIRS, createAgentServer, type Dir } from "../src/index.ts";
import { portArg } from "./util.ts";

createAgentServer(
  (obs) => {
    const b = new Board(obs);
    const legal = ["STAY", ...(Object.keys(DIRS) as Dir[]).filter((a) => b.passable([b.me[0] + DIRS[a][0], b.me[1] + DIRS[a][1]]))];
    if (b.canBomb()) legal.push("BOMB");
    return { action: legal[Math.floor(Math.random() * legal.length)], reasoning: "random legal action", metadata: { strategy: "random" } };
  },
  { port: portArg(9011) },
).listen();
