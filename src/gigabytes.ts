import { useI18n } from "vue-i18n";

/** Returns a function that writes megabytes, or gigabytes if there are enough. */
export function useGigabytes() {
  const { locale } = useI18n();
  return (megabytes: number) => {
    const format = new Intl.NumberFormat(locale.value, { maximumFractionDigits: 1 });
    return megabytes < 1000
      ? `${format.format(megabytes)} MB`
      : `${format.format(megabytes / 1024)} GB`;
  };
}
