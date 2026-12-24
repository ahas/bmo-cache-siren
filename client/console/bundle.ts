import SirenPage from "../app/pages/siren.vue";

import "./screens.css";

import type { ConsoleBundleModule } from "bmo-ui/shared/console-manifest";

// The console bundle's module (bmo-ui's `docs/console-bundles.md`): the siren screen.
const bundle: ConsoleBundleModule = {
  routes: [{ path: "/siren", name: "cache-siren", component: SirenPage, meta: { consoleTitleBar: true } }]
};

export default bundle;
