import type { AppVolume } from "../api";
import { Fader } from "./fader";

export type MixerProps = {
  game: AppVolume | null;
  chat: AppVolume | null;
  onGame: (vol: number) => Promise<void>;
  onChat: (vol: number) => Promise<void>;
};

/** Volume of the game and of the voice chat app, each only when it is making sound. */
export const Mixer = ({ game, chat, onGame, onChat }: MixerProps) => (
  <section id="mix" className="tile" aria-label="Game and chat volume">
    <div className="tile-in">
      {game && <Fader label={`${game.name} volume`} name="Game" value={game.vol} onChange={onGame} />}
      {chat && <Fader label={`${chat.name} volume`} name={chat.name} value={chat.vol} onChange={onChat} />}
    </div>
  </section>
);
