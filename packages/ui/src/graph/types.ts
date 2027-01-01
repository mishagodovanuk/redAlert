// Icon and colour per entity type.

export type Group = "infrastructure" | "people" | "companies" | "places" | "threats" | "other";
export type Look = { group: Group; colour: string; path: string };

const CIRCLE = "a9 9 0 0 0 0-18";

export const LOOKS: Record<string, Look> = {
  domain: { group: "infrastructure", colour: "#1E7BA6", path: `M12 3a9 9 0 1 0 0 18${CIRCLE}M3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18` },
  ip: { group: "infrastructure", colour: "#5A6FB8", path: "M4 4h16v7H4zM4 13h16v7H4zM7.5 7.5h1M7.5 16.5h1M12 7.5h5M12 16.5h5" },
  asn: { group: "infrastructure", colour: "#6B5CA5", path: "M12 3v6M12 15v6M9.4 13.5l-5 3M14.6 13.5l5 3M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6" },
  netblock: { group: "infrastructure", colour: "#6B5CA5", path: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z" },
  certificate: { group: "infrastructure", colour: "#80701A", path: "M12 3a6 6 0 1 0 0 12 6 6 0 0 0 0-12M8.5 14l-1.5 7 5-2.5 5 2.5-1.5-7M9.8 9l1.7 1.7 3-3.2" },
  url: { group: "infrastructure", colour: "#2F807D", path: "M10 14a4 4 0 0 0 5.7 0l3.6-3.6a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.6 3.6a4 4 0 0 0 5.7 5.7l1.6-1.6" },
  email: { group: "people", colour: "#A85A24", path: "M3 5h18v14H3zM3 6l9 7 9-7" },
  person: { group: "people", colour: "#B5602A", path: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8M4 21c0-9 16-9 16 0" },
  username: { group: "people", colour: "#B04A7E", path: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M16 8v5.5c0 3.5 5 3 5-1.5A9 9 0 1 0 17 19.5" },
  account: { group: "people", colour: "#B04A7E", path: "M3 5h18v14H3zM8.5 8.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4M5.5 16c0-3.5 6-3.5 6 0M14 10h4M14 14h4" },
  phone: { group: "people", colour: "#8F5A3C", path: "M6 3h4l1.5 5L9 10c1 2.5 2.5 4 5 5l2-2.5 5 1.5v4c0 1.5-1 3-3 3C10 21 3 14 3 6c0-2 1.5-3 3-3" },
  company: { group: "companies", colour: "#2F7D5B", path: "M5 21V3h9v18M14 9h5v12M3 21h18M8 7h3M8 11h3M8 15h3" },
  address: { group: "places", colour: "#8C5A2B", path: "M3 11l9-8 9 8M5.5 9v12h13V9M10 21v-6h4v6" },
  location: { group: "places", colour: "#8C5A2B", path: "M12 21c-9-9.5-6-18 0-18s9 8.5 0 18M12 7.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5" },
  file_hash: { group: "threats", colour: "#5D6970", path: "M6 3h8l5 5v13H6zM14 3v5h5M9.5 12v6M13.5 12v6M8 13.7h8M8 16.5h8" },
  malware: { group: "threats", colour: "#7D2048", path: "M8 9a4 4 0 0 1 8 0v6a4 4 0 0 1-8 0zM12 11v8M8 11H4M8 15H4M16 11h4M16 15h4M9 5.5L7.5 3M15 5.5L16.5 3" },
  vulnerability: { group: "threats", colour: "#A3363F", path: "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM12 8v5M12 16v.5" }
};

const OTHER: Look = { group: "other", colour: "#5D6970", path: "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12L4 7.5M12 12v9" };

/** Fallback for custom types. */
export const look = (type: string): Look => LOOKS[type] ?? OTHER;

export const GROUPS: Group[] = ["infrastructure", "people", "companies", "places", "threats", "other"];
