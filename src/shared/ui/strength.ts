/**
 * Rough strength estimate for the meter. Guidance only: the backend policy
 * (sshm-vault::policy) is the one that accepts or rejects.
 */
export type Strength = 0 | 1 | 2 | 3 | 4;

const COMMON = ["password", "contraseña", "qwerty", "123456", "admin", "letmein", "welcome", "abc123", "secret", "master"];

export function estimateStrength(pw: string): Strength {
  const chars = [...pw];
  if (chars.length === 0) return 0;
  const lower = pw.toLowerCase();
  if (COMMON.some((c) => lower.includes(c)) && chars.length < 20) return 0;
  const unique = new Set(lower).size;
  if (chars.length < 12 || unique < 5) return chars.length >= 8 ? 1 : 0;

  let classes = 0;
  if (/[a-z]/.test(pw)) classes++;
  if (/[A-Z]/.test(pw)) classes++;
  if (/\d/.test(pw)) classes++;
  if (/[^A-Za-z0-9]/.test(pw)) classes++;
  const words = pw.trim().split(/[\s\-_.]+/).filter((w) => w.length >= 3).length;

  let score = 2;
  if (chars.length >= 16 || classes >= 3) score = 3;
  if (chars.length >= 20 && (classes >= 2 || words >= 4)) score = 4;
  return score as Strength;
}
