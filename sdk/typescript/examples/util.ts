export function portArg(fallback: number): number {
  const i = process.argv.indexOf("--port");
  return i >= 0 ? Number(process.argv[i + 1]) : Number(process.env.PORT ?? fallback);
}

export const reply = (action: string, reasoning: string, strategy: string) => ({ action, reasoning, metadata: { strategy } });

export const pick = <T>(xs: T[]): T => xs[Math.floor(Math.random() * xs.length)];
