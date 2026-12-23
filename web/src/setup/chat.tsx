import { useState } from "react";

import { Loader } from "@/components/dithercn/loader";

import type { Setup, SoundApp } from "./api";
import { Button, Icon, Tile } from "./parts";
import type { Change, FoundApps } from "./use-setup";

const USUAL: SoundApp = { exe: "Discord.exe", name: "Discord" };
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export const Chat = ({ chat, sounds, change }: { chat: Setup["chat"]; sounds: FoundApps; change: Change }) => {
  const [wrong, setWrong] = useState("");
  const choices = [USUAL, ...(sounds.found?.sound ?? []), chat].filter((app, i, all) => all.findIndex((other) => same(other.exe, app.exe)) === i);
  const { name } = choices.find((app) => same(app.exe, chat.exe))!;

  const pick = async ({ exe, name }: SoundApp) => {
    setWrong("");
    setWrong((await change("chat", { exe }, { chat: { exe, name, running: chat.running } })) ?? "");
  };

  return (
    <Tile id="chat" title="Voice chat" about="While you play, a slider on your dashboard changes how loud this app is, without touching the game.">
      <fieldset className="chips">
        <legend className="sr-only">App you use for voice chat</legend>
        {choices.map((app) => (
          <label key={app.exe.toLowerCase()} className="chip">
            <input type="radio" name="chat" className="sr-only" checked={same(app.exe, chat.exe)} onChange={() => void pick(app)} />
            <Icon name="check" />
            <span>{app.name}</span>
          </label>
        ))}
      </fieldset>
      <div className="row plain">
        <p className="small" role="status">
          {wrong ||
            (chat.running
              ? `${name} is open. Use another app? Open it, then look again.`
              : `${name} isn’t open right now, so its slider stays hidden. Use another app? Open it, then look again.`)}
        </p>
        <Button off={sounds.looking} onClick={() => void sounds.look()}>
          Look again
          {sounds.looking && <Loader variant="dots" size="sm" cell={2} label="Looking for open apps" />}
        </Button>
      </div>
    </Tile>
  );
};
