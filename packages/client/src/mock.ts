// Mock transport for running the UI in a browser and for tests.
import type { ApiError, Op, Request, Response, Transport } from "./index";

type Answers = { [O in Op]?: (request: Extract<Request, { op: O }>) => Extract<Response, { op: O }>["data"] };

/** Returns canned answers, no case is open. */
export function mockWith(answers: Answers): Transport {
  return async (request) => {
    const answer = answers[request.op] as ((r: Request) => unknown) | undefined;
    if (!answer) {
      const refused: ApiError = { code: "no_case_open" };
      throw refused;
    }
    return { op: request.op, data: answer(request) } as Response;
  };
}

export const mock = mockWith({
  "app.info": () => ({ version: "0.0.0-mock", contract: 1, languages: ["en", "uk"] }),
  "case.list": () => []
});