// The hero's landscape: a local, responsive photo (CC0, see assets/hero/SOURCE.md).
// Wide 4:3 frame on tablet/desktop, a separate portrait crop on phones.
// If the image fails, .hero's sky gradient stays behind it (fallback only).
const wide = [1280, 1920, 2560, 3200];
const tall = [640, 960, 1290];
const set = (name: string, widths: number[], ext: string) => widths.map((w) => `/hero/${name}-${w}.${ext} ${w}w`).join(", ");

export function HeroPhoto() {
  return (
    <div className="hero-photo" aria-hidden="true">
      <picture>
        <source media="(max-width: 700px)" type="image/avif" srcSet={set("meadow-tall", tall, "avif")} sizes="100vw" />
        <source media="(max-width: 700px)" type="image/webp" srcSet={set("meadow-tall", tall, "webp")} sizes="100vw" />
        <source media="(max-width: 700px)" srcSet={set("meadow-tall", tall, "jpg")} sizes="100vw" />
        <source type="image/avif" srcSet={set("meadow-wide", wide, "avif")} sizes="100vw" />
        <source type="image/webp" srcSet={set("meadow-wide", wide, "webp")} sizes="100vw" />
        <img
          src="/hero/meadow-wide-1920.jpg"
          srcSet={set("meadow-wide", wide, "jpg")}
          sizes="100vw"
          alt=""
          width={1920}
          height={1446}
          fetchPriority="high"
          decoding="async"
        />
      </picture>
    </div>
  );
}
