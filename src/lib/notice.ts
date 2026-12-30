import { fill, isKey, t, type Lang } from "./i18n";

/**
 * A notice's text in `lang`: a key of the dictionary with its argument, or a ready sentence of the core (it knows best
 * what went wrong). What became of a job comes as "title\u0001reason" when there is a reason.
 */
export function notice(lang: Lang, key: string, arg = ""): string {
  if (!isKey(key)) return key;
  const [name, why = ""] = arg.split("\u0001");
  return fill(t(lang, key), { arg: name, why }).trim();
}
