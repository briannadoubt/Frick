import { readFileSync } from "node:fs";
const config = JSON.parse(readFileSync(".frick/starter.json", "utf8"));
const port = Number(process.env.FRICK_PORT ?? config.port);
const target = "http://127.0.0.1:" + port;
export default {
  root: "web",
  server: {
    host: "127.0.0.1",
    fs: { allow: [".", "../generated/typescript", "../node_modules"], deny: ["**/.frick/**", "**/.git/**", "**/.env*"] },
    proxy: { "/auth/": target, "/objects/": target, "/share/": target, "/_frick/sync": { target, ws: true } },
  },
};
