import { expect, test } from "vitest";
import { factName, pathsOf, withRule } from "./pick";
import { blank } from "./record";

test("a click on one value finds all like it", () => {
  const list = { data: [{ name: "a", ips: ["1", "2"] }, { name: "b", ips: [] }], total: 2 };
  expect(pathsOf(list, ["data", 0, "name"])).toEqual({ each: "$.data[*]", value: "$.name" });
  expect(pathsOf(list, ["data", 0, "ips", 1])).toEqual({ each: "$.data[*]", value: "$.ips[*]" });
  expect(pathsOf(list, ["total"])).toEqual({ each: "$", value: "$.total" });
  expect(pathsOf(["a", "b"], [1])).toEqual({ each: "$", value: "$[*]" });
  expect(pathsOf("a", [])).toEqual({ each: "$", value: "$" });
});

test("columns of a table without names keep their place", () => {
  expect(pathsOf([["when", "url"], ["1", "a"]], [1, 1])).toEqual({ each: "$[*]", value: "$[1]" });
});

test("elements of XML and pages are found, however many there are", () => {
  const item = (t: string) => ({ "@id": "1", title: [{ "#text": t }] });
  const xml = { rss: [{ "dc:list": [{ item: [item("a"), item("b")] }] }] };
  expect(pathsOf(xml, ["rss", 0, "dc:list", 0, "item", 1, "title", 0, "#text"])).toEqual({ each: "$.rss[*]['dc:list'][*].item[*]", value: "$.title[*]['#text']" });
  expect(pathsOf({ "it's": 1 }, ["it's"]).value).toBe("$['it\\'s']");
});

test("facts get a name from their field", () => {
  expect(factName(["a", 0, "firstSeen"])).toBe("first_seen");
  expect(factName(["x", "@data-id"])).toBe("data_id");
  expect(factName(["title", 0, "#text"])).toBe("title");
  expect(factName([0])).toBe("value");
});

test("the first rule takes the place of the empty one", () => {
  const one = withRule(blank("http"), "main", { each: "$[*]", value: "$.a" }, { type: "ip", property: null });
  expect(one.mapping).toMatchObject([{ each: "$[*]", value: "$.a", type: "ip", relation: "related_to", request: null }]);
  const two = withRule({ ...one, requests: [...one.requests, ...one.requests] }, "main", { each: "$", value: "$.b" }, { type: null, property: "b" });
  expect(two.mapping).toHaveLength(2);
  expect(two.mapping[1]).toMatchObject({ property: "b", relation: null, type: null, request: "main" });
});
