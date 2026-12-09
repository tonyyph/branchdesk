import { StatusBar } from "expo-status-bar";
import { useCallback, useEffect, useState } from "react";
import { Button, Linking, Platform, StyleSheet, Text, View } from "react-native";
import { createTracer } from "../../../packages/rn-trace/src/index.ts";
import { createApi } from "../src/api.ts";
import { ALLOWLIST, runScenario } from "../src/flow.ts";
import type { Mode } from "../src/merge.ts";

/**
 * Ledger demo. The backend runs on your Mac (examples/ledger-demo/backend).
 * - Android emulator: the Mac's loopback is 10.0.2.2
 * - iOS Simulator: it shares the Mac's network, 127.0.0.1
 * - a physical phone: set EXPO_PUBLIC_DEMO_BACKEND to http://<your Mac's LAN IP>:8787
 *   and start the backend with --host 0.0.0.0 (see README)
 */
const BACKEND =
  process.env.EXPO_PUBLIC_DEMO_BACKEND ?? (Platform.OS === "android" ? "http://10.0.2.2:8787" : "http://127.0.0.1:8787");

type Row = { key: string; label: string; amount: string; status: string };

export default function App() {
  const [rows, setRows] = useState<Row[]>([]);
  const [status, setStatus] = useState("Tap a run, or open …/--/run?mode=good");

  const run = useCallback(async (mode: Mode) => {
    setStatus(`Running ${mode} against ${BACKEND}…`);
    // on in this demo build; a production build leaves it off (the default)
    const tracer = createTracer({ enabled: true, runId: mode, sourceId: `mobile.${Platform.OS}`, allowlist: ALLOWLIST });
    try {
      const out = await runScenario(tracer, createApi(BACKEND, (url, init) => fetch(url, init)), mode);
      setRows(out.rows);
      setStatus(`${mode}: ${out.rows.length} rows · request ids ${out.requestIds.join(", ")}`);
    } catch (e) {
      setStatus(`${mode} failed: ${e instanceof Error ? e.message : String(e)} (is the backend running on ${BACKEND}?)`);
    }
  }, []);

  // deep link: exp://…/--/run?mode=bad runs at once (used by the README's scripted path)
  useEffect(() => {
    const go = (url: string | null | undefined) => {
      const m = url ? /[?&]mode=(good|bad)/.exec(url) : null;
      if (m) void run(m[1] as Mode);
    };
    void Linking.getInitialURL().then(go);
    const sub = Linking.addEventListener("url", (e) => go(e.url));
    return () => sub.remove();
  }, [run]);

  return (
    <View style={styles.container}>
      <Text style={styles.title}>Transactions</Text>
      <View style={styles.buttons}>
        <Button title="Run good" onPress={() => void run("good")} />
        <Button title="Run bad" onPress={() => void run("bad")} />
      </View>
      {rows.map((r) => (
        <Text key={r.key} style={styles.row}>
          {r.label} · {r.amount} · {r.status}
        </Text>
      ))}
      <Text style={styles.status}>{status}</Text>
      <StatusBar style="auto" />
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, backgroundColor: "#fff", padding: 24, paddingTop: 80, gap: 12 },
  title: { fontSize: 22, fontWeight: "600" },
  buttons: { flexDirection: "row", gap: 12 },
  row: { fontSize: 16 },
  status: { marginTop: 16, color: "#555" },
});
