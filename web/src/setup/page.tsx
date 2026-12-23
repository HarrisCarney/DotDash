import { useEffect } from "react";

import { Apps } from "./apps";
import { Chat } from "./chat";
import { Connect } from "./connect";
import { Finish } from "./finish";
import { Pc } from "./pc";
import { useFound, useSetup } from "./use-setup";
import type { Problem } from "./use-setup";
import { Working } from "./working";

const Trouble = ({ problem }: { problem: Exclude<Problem, null> }) => (
  <div className="trouble" role="alert">
    {problem === "key" ? (
      <>
        <b>Open this page from Dotdash.</b>
        <p>Right-click the Dotdash icon by the clock and choose “Open setup page”. The icon may be behind the small arrow.</p>
      </>
    ) : (
      <>
        <b>Dotdash isn’t answering.</b>
        <p>If it has stopped, start it again from the Start menu. This page carries on by itself.</p>
      </>
    )}
  </div>
);

export const Page = () => {
  const { setup, problem, settled, change, askWindows } = useSetup();
  const found = useFound();
  const { look } = found;
  const missed = found.found === null && !found.looking;

  // Dotdash was away while its apps were looked up.
  useEffect(() => {
    if (problem === null && setup !== null && missed) void look();
  }, [problem]); // only when it comes back, not in a loop while looking keeps failing

  return (
    <div className="page">
      <header>
        <img src="/home-icon.png" alt="" width={48} height={48} />
        <h1>
          Dotdash <span>setup</span>
        </h1>
      </header>
      {problem && <Trouble problem={problem} />}
      {setup && (
        <main inert={problem !== null}>
          <Connect pair={setup.pair} connected={setup.connected} publicNetwork={setup.publicNetwork} blocked={setup.fps === "permission"} />
          <div className="column">
            {(setup.fps === "permission" || setup.fps === "signout") && <Finish step={setup.fps} askWindows={askWindows} />}
            <Apps apps={setup.apps} settled={settled} finder={found} change={change} />
            <Chat chat={setup.chat} sounds={found} change={change} />
            <Pc setup={setup} change={change} askWindows={askWindows} />
          </div>
          <Working setup={setup} />
        </main>
      )}
    </div>
  );
};
