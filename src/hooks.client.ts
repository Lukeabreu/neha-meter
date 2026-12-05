import type { HandleClientError } from "@sveltejs/kit/hooks";

// The error page has no devtools to point to in a release build, so it says what failed;
// the stack still goes to the log file through the console.
export const handleError: HandleClientError = ({ kind, error }) => {
  if (kind !== "unknown") return;
  console.error(error);
  if (error instanceof Error) return { message: `${error.name}: ${error.message}` };
};
