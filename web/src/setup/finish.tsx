import { useEffect, useRef, useState } from "react";

import { Loader } from "@/components/dithercn/loader";
import { fillStyle } from "@/lib/dither";

import { Button, Icon, Tile } from "./parts";
import type { AskWindows } from "./use-setup";

/** Only here while Windows' one-time permission is missing or not active yet. */
export const Finish = ({ step, askWindows }: { step: "permission" | "signout"; askWindows: AskWindows }) => {
  const [asking, setAsking] = useState(false);
  const [wrong, setWrong] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const shown = useRef(step);

  // The button is gone in the second step, so take the keyboard along.
  useEffect(() => {
    if (shown.current !== step) box.current?.querySelector("h2")?.focus();
    shown.current = step;
  }, [step]);

  const ask = async () => {
    setAsking(true);
    setWrong("");
    setWrong((await askWindows("permission")) ?? "");
    setAsking(false);
  };

  const band = <div className="band" aria-hidden="true" style={fillStyle("hatched", { color: "--use", cell: 3 })} />;
  return (
    <div className="finish" ref={box}>
      {step === "signout" ? (
        <Tile title="Sign out once to finish">
          <p>Windows said yes. Now sign out of Windows and back in, and Dotdash can show your FPS. Restarting your PC does the same.</p>
          <p className="about">Everything else already works, so there’s no rush.</p>
          {band}
        </Tile>
      ) : (
        <Tile title="Finish setup" about="Dotdash needs your OK in Windows, just once, for two things:">
          <ul className="reasons">
            <li>
              <b>Counting frames</b>
              <span>so it can show your FPS while you play.</span>
            </li>
            <li>
              <b>Letting your iPad or phone in</b>
              <span>through the Windows firewall, on your home network.</span>
            </li>
          </ul>
          <div className="actions">
            <Button main off={asking} onClick={ask}>
              {wrong ? "Try again" : "Finish setup"}
            </Button>
            {asking && <Loader variant="dots" size="sm" cell={2} role="presentation" label="" />}
          </div>
          <div role="status">
            {asking ? (
              <p className="small">
                <b>Windows is asking you now. Choose Yes.</b> If you don’t see it, look for a shield on the taskbar.
              </p>
            ) : wrong ? (
              <p className="hint">
                <Icon name="alert" className="warn" />
                <span>{wrong} Nothing has changed, and you can try again whenever you like.</span>
              </p>
            ) : (
              <p className="small">Windows will ask if Dotdash may make changes to your device. Choose Yes. After that, you sign out and back in once.</p>
            )}
          </div>
          {band}
        </Tile>
      )}
    </div>
  );
};
