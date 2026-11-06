import { routerSearch } from "./router-search";
it("round trips opaque callback values and repeated parameters without coercion", () => {
  const query = "?code=12345678901234567890&state=1e400&state=false&value=%2B%2F%3D&__proto__=opaque";
  expect(routerSearch.stringifySearch(routerSearch.parseSearch(query))).toBe(query);
});
