import { useEffect } from "react";

import { api } from "@/shared/ipc/client";

import { useBulk } from "./bulkStore";

/** Keeps bulk runs in sync with the backend wherever the user is. */
export function BulkEvents() {
  useEffect(() => {
    const runs = api.onBulk((r) => useBulk.getState().apply(r));
    const output = api.onBulkOutput((e) => useBulk.getState().output(e));
    api.bulkRunsList().then((l) => useBulk.getState().load(l), () => undefined);
    return () => {
      void runs.then((u) => u());
      void output.then((u) => u());
    };
  }, []);
  return null;
}
