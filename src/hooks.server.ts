import { dev } from "$app/env";
import type { Handle } from "@sveltejs/kit/hooks";
import { qaLiveMock } from "../scripts/qa-live-mock.ts";

const background =
  "html, body { min-height: 100%; background: radial-gradient(circle at 20% 0%, #354d73, transparent 55%), linear-gradient(135deg, #18273b, #253f59 45%, #15162c); }";
const qaPages = new Set(["/live", "/live.html", "/settings", "/settings.html"]);

export const handle: Handle = ({ event, resolve }) =>
  resolve(event, {
    transformPageChunk: ({ html }) => {
      if (!dev || !qaPages.has(event.url.pathname)) return html;
      return html.replace("<head>", `<head><script>${qaLiveMock}</script><style>${background}</style>`);
    }
  });
