import { Clock } from "./components/clock";
import { Apps, Sound } from "./components/controls";
import { Fps } from "./components/fps";
import { Mixer } from "./components/mixer";
import { Stat } from "./components/stat";
import { usePanel } from "./use-panel";

/** Colour for a temperature that gets worrying at `hot` degrees. */
const heat = (value: number | null, hot: number) =>
  value === null || value < hot - 18
    ? { color: "--ok" }
    : value < hot - 8
      ? { color: "--use" }
      : value < hot
        ? { color: "--warm" }
        : { color: "--hot", alarm: true };

export const App = () => {
  const { view, lost, message, say, act } = usePanel();
  const { state, layout, history } = view ?? {};
  const sliders = Number(layout?.gameVolume) + Number(layout?.chatVolume);

  return (
    <>
      {state && layout && (
        <main id="p" className={lost ? "lost" : undefined} data-sliders={sliders} data-gauges={layout.cpuTemp ? 4 : 3}>
          <section id="read" aria-label="Readings">
            {layout.playing ? (
              <Fps value={state.fps} state={state.fpsState} history={history ?? []} seconds={state.game?.seconds ?? 0} />
            ) : (
              <Clock />
            )}
            <div id="gauges">
              <Stat id="cpu" label="CPU" value={state.cpu} unit="%" color="--use" icon="chip" iconClass="cpu" />
              <Stat id="gpu" label="GPU" value={state.gpu} unit="%" color="--use" icon="card" iconClass="gpu" />
              {layout.cpuTemp && (
                <Stat id="cpuT" label="CPU temp" value={state.cpuT} unit="°C" {...heat(state.cpuT, 90)} icon="heat" iconClass="cpu" />
              )}
              <Stat id="gpuT" label="GPU temp" value={state.gpuT} unit="°C" {...heat(state.gpuT, 85)} icon="heat" iconClass="gpu" />
            </div>
            {sliders > 0 && (
              <Mixer
                game={layout.gameVolume ? state.mix.game : null}
                chat={layout.chatVolume ? state.mix.chat : null}
                onGame={(v) => act("gamevol", { v })}
                onChat={(v) => act("chatvol", { v })}
              />
            )}
          </section>
          <Sound
            state={state}
            onMic={() => void act("mic")}
            onMute={() => void act("mute")}
            onUp={() => void act("volup")}
            onDown={() => void act("voldown")}
          />
          <Apps
            apps={state.apps}
            onLaunch={(i, name) => {
              void act("launch", { i });
              say(`Opening ${name}`);
            }}
          />
        </main>
      )}
      <div id="msg" role="status">
        {message}
      </div>
    </>
  );
};
