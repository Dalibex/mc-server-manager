import { useI18n } from "vue-i18n";

/** Returns a function that writes megabytes as gigabytes, in the language of the app. */
export function useGigabytes() {
  const { locale } = useI18n();
  return (megabytes: number) => {
    const format = new Intl.NumberFormat(locale.value, { maximumFractionDigits: 1 });
    return `${format.format(megabytes / 1024)} GB`;
  };
}
