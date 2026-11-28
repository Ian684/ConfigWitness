interface ParseContext {
  source: string;
}

interface SourceAwareJson {
  parse(text: string, revive: (key: string, value: unknown, context?: ParseContext) => unknown): unknown;
  rawJSON?: (text: string) => unknown;
}

const sourceAware: SourceAwareJson = JSON;

export function parseExactJson(text: string, precisionMessage: string): unknown {
  return sourceAware.parse(text, (_key, value, context) => {
    if (typeof value !== "number" || !Number.isInteger(value) || Number.isSafeInteger(value)) return value;
    if (!context || typeof sourceAware.rawJSON !== "function") {
      throw new Error(precisionMessage);
    }
    return /^-?\d+$/.test(context.source) ? BigInt(context.source) : value;
  });
}

export function stringifyWireJson(value: unknown, space?: number | string): string | undefined {
  return JSON.stringify(value, (_key, item: unknown) => {
    if (typeof item !== "bigint") return item;
    if (typeof sourceAware.rawJSON !== "function") {
      throw new TypeError("This browser cannot serialize exact integers.");
    }
    return sourceAware.rawJSON(item.toString());
  }, space);
}
