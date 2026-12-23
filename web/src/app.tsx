import { Apps, Sound } from "./components/controls";
import { Fps } from "./components/fps";
import { Stat } from "./components/stat";
import { usePanel } from "./use-panel";

/** Colour for a temperature that gets worrying at `hot` degrees. */
const heat = (value: number | null | undefined, hot: number) =>
  value == null || value < hot - 18
    ? { color: "--ok" }
    : value < hot - 8
      ? { color: "--use" }
      : value < hot
        ? { color: "--warm" }
        : { color: "--hot", alarm: true };

const WHY = { closed: "RivaTuner is closed", denied: "RivaTuner is blocking access" } as Record<string, string>;

export const App = () => {
  const { state, history, lost, message, say, act } = usePanel();
  const fps = state?.fps ?? null;

  return (
    <>
      <main id="p" className={lost ? "lost" : undefined}>
        <section id="read" aria-label="Readings">
          <Fps value={fps} history={history} note={state && fps === null ? (WHY[state.riva] ?? "No game detected") : undefined} />
          <Stat id="cpu" label="CPU" value={state?.cpu ?? null} unit="%" color="--use" icon="chip" iconClass="cpu" />
          <Stat id="gpu" label="GPU" value={state?.gpu ?? null} unit="%" color="--use" icon="card" iconClass="gpu" />
          <Stat id="cpuT" label="CPU temp" value={state?.cpuT ?? null} unit="°C" {...heat(state?.cpuT, 90)} icon="heat" iconClass="cpu" />
          <Stat id="gpuT" label="GPU temp" value={state?.gpuT ?? null} unit="°C" {...heat(state?.gpuT, 85)} icon="heat" iconClass="gpu" />
        </section>
        <Sound
          state={state}
          onMic={() => act("mic")}
          onMute={() => act("mute")}
          onUp={() => act("volup")}
          onDown={() => act("voldown")}
        />
        <Apps
          apps={state?.apps}
          onLaunch={(i, name) => {
            act("launch", i);
            say(`Opening ${name}`);
          }}
        />
      </main>
      <div id="msg" role="status">
        {message}
      </div>
    </>
  );
};
