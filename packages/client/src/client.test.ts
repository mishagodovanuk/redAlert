import { expect, test } from "vitest";
import { ApiFailure, Client } from "./index";
import { mock, mockWith } from "./mock";

test("an answer arrives with its own type", async () => {
  const info = await new Client(mock).call({ op: "app.info" });
  expect(info.languages).toEqual(["en", "uk"]);
});

test("an engine error keeps its code", async () => {
  const client = new Client(() => Promise.reject({ code: "bad_request" }));
  await expect(client.call({ op: "app.info" })).rejects.toMatchObject({ code: "bad_request" });
});

test("flaws of a source arrive with their fields", async () => {
  const flaws = [{ field: "name", flaw: "missing" }];
  const client = new Client(() => Promise.reject({ code: "flawed", flaws }));
  await expect(client.call({ op: "source.defaults" })).rejects.toMatchObject({ code: "flawed", flaws });
});

test("a lost connection is not mistaken for an engine error", async () => {
  const client = new Client(() => Promise.reject(new Error("gone")));
  const error = await client.call({ op: "app.info" }).catch((e: unknown) => e);
  expect(error).toBeInstanceOf(ApiFailure);
  expect(error).toMatchObject({ code: "unavailable" });
});

test("arguments reach the engine and an operation may answer with nothing", async () => {
  const client = new Client(mockWith({ "case.restore": (r) => `${r.args.name} ${r.args.backup}`, "history.undo": () => null }));
  expect(await client.call({ op: "case.restore", args: { name: "A", backup: "1" } })).toBe("A 1");
  expect(await client.call({ op: "history.undo" })).toBeNull();
  await expect(client.call({ op: "case.info" })).rejects.toMatchObject({ code: "no_case_open" });
});
