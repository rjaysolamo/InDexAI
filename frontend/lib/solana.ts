export function formatRawAmount(
  rawAmount: string,
  decimals: number | null,
): string {
  let validInteger = rawAmount.length > 0;
  for (let index = 0; index < rawAmount.length; index += 1) {
    const digit = rawAmount[index];
    if (digit < "0" || digit > "9") {
      validInteger = false;
      break;
    }
  }
  if (!validInteger) return rawAmount + " raw units";

  if (
    decimals === null ||
    !Number.isInteger(decimals) ||
    decimals < 0 ||
    decimals > 255
  ) {
    return rawAmount + " raw units";
  }

  let normalized = rawAmount;
  while (normalized.length > 1 && normalized.startsWith("0")) {
    normalized = normalized.slice(1);
  }
  if (decimals === 0) return normalized;

  const padded = normalized.padStart(decimals + 1, "0");
  const whole = padded.slice(0, -decimals);
  const fraction = padded.slice(-decimals).replace(/0+$/, "");
  return fraction ? whole + "." + fraction : whole;
}
