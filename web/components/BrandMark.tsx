// The app icon (Zen Glass), resized from src-tauri/icons/icon-source-1024.png.
export function BrandMark({ size = 28, alt = "" }: { size?: number; alt?: string }) {
  // 2x screens: never smaller than twice the drawn size
  const src = size <= 96 ? "/icon-192.png" : "/icon-512.png";
  return <img className="brand-mark" src={src} width={size} height={size} alt={alt} decoding="async" />;
}
