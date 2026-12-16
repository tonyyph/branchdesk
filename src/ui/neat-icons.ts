// Neat Icons Free, "rounded-stroke" style drawn in currentColor (neaticons.com).
// Licence: free for personal and commercial projects; do not resell or
// redistribute the icons as an icon set. Only the icons the app uses are
// kept here, converted from their SVG files to element lists (no raw HTML).
// 24 px grid, 1.5 px rounded strokes.

export type NeatElement = readonly [
  tag: "path" | "circle" | "rect" | "line" | "ellipse" | "polyline" | "polygon",
  attrs: Readonly<Record<string, string>>
];

export const NEAT = {
  "book-open": [
    ["path", {"d": "M12 7.25L9.78 6C8.53 5.3 7.39 5 5.96 5L3.8 5C3.06 5 2.75 5.32 2.75 6.05L2.75 16.2C2.75 16.93 3.06 17.25 3.8 17.25L5.96 17.25C7.39 17.25 8.53 17.55 9.78 18.25L12 19.5L12 7.25Z", "transform": "translate(0 -0.25)", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M12 7.25L14.22 6C15.47 5.3 16.61 5 18.04 5L20.2 5C20.93 5 21.25 5.32 21.25 6.05L21.25 16.2C21.25 16.93 20.93 17.25 20.2 17.25L18.04 17.25C16.61 17.25 15.47 17.55 14.22 18.25L12 19.5L12 7.25Z", "transform": "translate(0 -0.25)", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "check-circle": [
    ["circle", {"cx": "12", "cy": "12", "r": "9.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M7.75 11.75L9.92 13.92C10.5 14.5 11 14.5 11.58 13.92L16.25 9.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "check": [
    ["path", {"d": "M4.5 12.25L8.4 16.15C9.17 16.92 9.83 16.92 10.6 16.15L19.5 7.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "flag": [
    ["path", {"d": "M5 3.75L17 3.75C18.75 3.75 19.07 4.36 18.07 5.8L16.52 8C16.16 8.53 16.16 8.97 16.52 9.5L18.07 11.7C19.07 13.14 18.75 13.75 17 13.75L5 13.75L5 3.75Z", "transform": "translate(0.18 -0.5)", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M5 3.75V21.25", "transform": "translate(0.18 -0.5)", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "files": [
    ["path", {"d": "M8.25 6.39C8.25 3.84 9.34 2.75 11.89 2.75L14.18 2.75C14.4 2.75 14.57 2.82 14.73 2.98L19.02 7.27C19.18 7.43 19.25 7.6 19.25 7.82L19.25 14.11C19.25 16.66 18.16 17.75 15.61 17.75L11.89 17.75C9.34 17.75 8.25 16.66 8.25 14.11L8.25 6.39Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M13.5 2.75L13.5 6.55C13.5 7.92 14.09 8.5 15.45 8.5L19.25 8.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M8.25 6.25L8.25 6.25C5.8 6.25 4.75 7.3 4.75 9.75L4.75 17.61C4.75 20.16 5.84 21.25 8.39 21.25L12.25 21.25C14.7 21.25 15.75 20.2 15.75 17.75L15.75 17.75", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "list": [
    ["path", {"d": "M9 6H20", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M9 12H20", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M9 18H20", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["circle", {"cx": "4.5", "cy": "6", "r": "1.25", "fill": "currentColor"}],
    ["circle", {"cx": "4.5", "cy": "12", "r": "1.25", "fill": "currentColor"}],
    ["circle", {"cx": "4.5", "cy": "18", "r": "1.25", "fill": "currentColor"}],
  ],
  "sticky-note": [
    ["path", {"d": "M3.75 8.3C3.75 5.12 5.12 3.75 8.3 3.75L15.7 3.75C18.89 3.75 20.25 5.12 20.25 8.3L20.25 14.18C20.25 14.4 20.18 14.57 20.02 14.73L14.73 20.02C14.57 20.18 14.4 20.25 14.18 20.25L8.3 20.25C5.12 20.25 3.75 18.89 3.75 15.7L3.75 8.3Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M20.25 13.5L15.45 13.5C14.09 13.5 13.5 14.09 13.5 15.45L13.5 20.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "git-branch": [
    ["circle", {"cx": "6.5", "cy": "5.5", "r": "2.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["circle", {"cx": "6.5", "cy": "18.5", "r": "2.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["circle", {"cx": "17.5", "cy": "6.5", "r": "2.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M6.5 7.75V16.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M17.5 8.75A9.75 9.75 0 0 1 8.75 18.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "activity": [
    ["path", {"d": "M2.75 12L6.27 12C6.78 12 7.07 11.79 7.25 11.31L8.52 7.74C9.21 5.82 9.79 5.82 10.48 7.74L13.52 16.26C14.21 18.18 14.79 18.18 15.48 16.26L16.75 12.69C16.93 12.21 17.22 12 17.73 12L21.25 12", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "globe": [
    ["circle", {"cx": "12", "cy": "12", "r": "9.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M2.75 12H21.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M11.4 3.6C9.3 6.2 8.25 8.9 8.25 12C8.25 15.1 9.3 17.8 11.4 20.4H12.6C14.7 17.8 15.75 15.1 15.75 12C15.75 8.9 14.7 6.2 12.6 3.6Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "database": [
    ["path", {"d": "M4.75 6A7.25 3 0 0 1 19.25 6V18A7.25 3 0 0 1 4.75 18Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M5.35 7.2A7.25 3 0 0 0 18.65 7.2", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M5.35 13.2A7.25 3 0 0 0 18.65 13.2", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "clipboard": [
    ["path", {"d": "M4.75 8.25C4.75 5.8 5.8 4.75 8.25 4.75L8.25 4.75L8.25 4.05C8.25 3.14 8.64 2.75 9.55 2.75L14.45 2.75C15.36 2.75 15.75 3.14 15.75 4.05L15.75 4.75L15.75 4.75C18.2 4.75 19.25 5.8 19.25 8.25L19.25 16.7C19.25 19.89 17.89 21.25 14.7 21.25L9.3 21.25C6.12 21.25 4.75 19.89 4.75 16.7L4.75 8.25Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M8.25 4.75L8.25 5.45C8.25 6.36 8.64 6.75 9.55 6.75L14.45 6.75C15.36 6.75 15.75 6.36 15.75 5.45L15.75 4.75", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M8.5 12H15.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M8.5 16H13.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "upload": [
    ["path", {"d": "M12 15L12 4.16", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.32)"}],
    ["path", {"d": "M7.5 8L10.62 4.88C11.59 3.91 12.41 3.91 13.38 4.88L16.5 8", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.32)"}],
    ["path", {"d": "M4 15.5L4 16.6C4 19.33 5.17 20.5 7.9 20.5L16.1 20.5C18.83 20.5 20 19.33 20 16.6L20 15.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.32)"}],
  ],
  "search": [
    ["circle", {"cx": "10.5", "cy": "10.5", "r": "7", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M15.6 15.6L20.5 20.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M7.5 10.5A3 3 0 0 1 10.5 7.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "folder": [
    ["path", {"d": "M2.75 7.09C2.75 5.45 3.45 4.75 5.09 4.75L8.63 4.75C9.06 4.75 9.37 4.9 9.64 5.24L10.86 6.76C11.13 7.1 11.44 7.25 11.88 7.25L18.07 7.25C20.29 7.25 21.25 8.21 21.25 10.44L21.25 14.7C21.25 17.89 19.89 19.25 16.7 19.25L7.3 19.25C4.12 19.25 2.75 17.89 2.75 14.7L2.75 7.09Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M2.75 11.25H21.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "folder-open": [
    ["path", {"d": "M8.71 11.41C8.91 10.77 9.29 10.5 9.95 10.5L19.48 10.5C20.72 10.5 21.09 11.01 20.72 12.19L19.3 16.7C18.74 18.48 17.7 19.25 15.83 19.25L6.25 19.25L8.71 11.41Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0.2 0)"}],
    ["path", {"d": "M4.76 19.05C3.37 18.62 2.75 17.53 2.75 15.61L2.75 7.09C2.75 5.45 3.45 4.75 5.09 4.75L8.63 4.75C9.06 4.75 9.37 4.9 9.64 5.24L10.86 6.76C11.13 7.1 11.44 7.25 11.88 7.25L16.07 7.25C17.74 7.25 18.69 7.79 19.07 9", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0.2 0)"}],
  ],
  "plus": [
    ["path", {"d": "M12 5V19", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M5 12H19", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "edit": [
    ["path", {"d": "M7.61 17.64C6.48 17.9 6.1 17.52 6.36 16.39L7.01 13.6C7.04 13.47 7.09 13.38 7.18 13.28L14.86 5.6C15.83 4.63 16.66 4.63 17.62 5.6L18.4 6.38C19.36 7.34 19.36 8.17 18.4 9.14L10.72 16.82C10.63 16.91 10.53 16.96 10.4 16.99L7.61 17.64Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(-0.7 0.7)"}],
    ["path", {"d": "M13.41 7.05L16.95 10.59", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(-0.7 0.7)"}],
  ],
  "download": [
    ["path", {"d": "M12 3.5L12 14.35", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M7.5 10.5L10.62 13.62C11.59 14.59 12.41 14.59 13.38 13.62L16.5 10.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M4 15.5L4 16.6C4 19.33 5.17 20.5 7.9 20.5L16.1 20.5C18.83 20.5 20 19.33 20 16.6L20 15.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "monitor": [
    ["path", {"d": "M2.75 8.3C2.75 5.12 4.12 3.75 7.3 3.75L16.7 3.75C19.89 3.75 21.25 5.12 21.25 8.3L21.25 11.7C21.25 14.88 19.89 16.25 16.7 16.25L7.3 16.25C4.12 16.25 2.75 14.88 2.75 11.7L2.75 8.3Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M12 16.25V19.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M8 20.25H16", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "sun": [
    ["circle", {"cx": "12", "cy": "12", "r": "4", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M19 12L21 12", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M16.95 16.95L18.36 18.36", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M12 19L12 21", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M7.05 16.95L5.64 18.36", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M5 12L3 12", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M7.05 7.05L5.64 5.64", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M12 5L12 3", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M16.95 7.05L18.36 5.64", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "moon": [
    ["path", {"d": "M20.25 14.5A8.5 8.5 0 1 1 9.5 3.75A9 9 0 0 0 20.25 14.5Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0.03 -0.03)"}],
  ],
  "layout-sidebar": [
    ["path", {"d": "M3.75 8.3C3.75 5.12 5.12 3.75 8.3 3.75L15.7 3.75C18.89 3.75 20.25 5.12 20.25 8.3L20.25 15.7C20.25 18.89 18.89 20.25 15.7 20.25L8.3 20.25C5.12 20.25 3.75 18.89 3.75 15.7L3.75 8.3Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M9.25 3.75V20.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "settings": [
    ["path", {"d": "M9.65 5.55C10.03 5.33 10.22 5.05 10.28 4.62L10.38 3.97C10.5 3.19 10.89 2.86 11.67 2.86L12.33 2.86C13.11 2.86 13.5 3.19 13.62 3.97L13.72 4.62C13.78 5.05 13.97 5.33 14.35 5.55L16.41 6.74C16.79 6.96 17.12 6.98 17.53 6.82L18.15 6.58C18.88 6.3 19.36 6.47 19.75 7.14L20.08 7.72C20.47 8.39 20.38 8.89 19.77 9.38L19.25 9.8C18.91 10.07 18.76 10.38 18.76 10.81L18.76 13.19C18.76 13.63 18.91 13.93 19.25 14.2L19.77 14.62C20.38 15.11 20.47 15.61 20.08 16.28L19.75 16.86C19.36 17.53 18.88 17.7 18.15 17.42L17.53 17.18C17.12 17.02 16.79 17.04 16.41 17.26L14.35 18.45C13.97 18.67 13.78 18.95 13.72 19.38L13.62 20.03C13.5 20.8 13.11 21.14 12.33 21.14L11.67 21.14C10.89 21.14 10.5 20.8 10.38 20.03L10.28 19.38C10.22 18.95 10.03 18.67 9.65 18.45L7.59 17.26C7.21 17.04 6.88 17.02 6.47 17.18L5.85 17.42C5.12 17.7 4.64 17.53 4.25 16.86L3.92 16.28C3.53 15.61 3.63 15.11 4.24 14.62L4.75 14.2C5.09 13.93 5.24 13.63 5.24 13.19L5.24 10.81C5.24 10.38 5.09 10.07 4.75 9.8L4.24 9.38C3.63 8.89 3.53 8.39 3.92 7.72L4.25 7.14C4.64 6.47 5.12 6.3 5.85 6.58L6.47 6.82C6.88 6.98 7.21 6.96 7.59 6.74L9.65 5.55Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["circle", {"cx": "12", "cy": "12", "r": "3", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "notification": [
    ["path", {"d": "M17.25 10.25L17.25 15.08C17.25 15.55 17.39 15.89 17.73 16.23L19.04 17.54C19.19 17.69 19.25 17.84 19.25 18.05L19.25 18.05C19.25 18.19 19.19 18.25 19.05 18.25L4.95 18.25C4.81 18.25 4.75 18.19 4.75 18.05L4.75 18.05C4.75 17.84 4.81 17.69 4.96 17.54L6.27 16.23C6.61 15.89 6.75 15.55 6.75 15.08L6.75 10.25A5.25 5.25 0 0 1 17.25 10.25Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.25)"}],
    ["path", {"d": "M12 5V3.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.25)"}],
    ["path", {"d": "M10 21.25H14", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.25)"}],
  ],
  "bot": [
    ["path", {"d": "M4.25 11.8C4.25 8.62 5.62 7.25 8.8 7.25L15.2 7.25C18.39 7.25 19.75 8.62 19.75 11.8L19.75 15.2C19.75 18.39 18.39 19.75 15.2 19.75L8.8 19.75C5.62 19.75 4.25 18.39 4.25 15.2L4.25 11.8Z", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 0.5)"}],
    ["path", {"d": "M12 5V7.25", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "butt", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 0.5)"}],
    ["circle", {"cx": "12", "cy": "3.75", "r": "1.25", "fill": "currentColor", "transform": "translate(0 0.5)"}],
    ["circle", {"cx": "9", "cy": "12.25", "r": "1.1", "fill": "currentColor", "transform": "translate(0 0.5)"}],
    ["circle", {"cx": "15", "cy": "12.25", "r": "1.1", "fill": "currentColor", "transform": "translate(0 0.5)"}],
    ["path", {"d": "M10 16H14", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 0.5)"}],
  ],
  "close": [
    ["path", {"d": "M6 6L18 18", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
    ["path", {"d": "M18 6L6 18", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10"}],
  ],
  "arrow-up": [
    ["path", {"d": "M12 19.5L12 5.16", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.32)"}],
    ["path", {"d": "M6 10.5L10.62 5.88C11.59 4.91 12.41 4.91 13.38 5.88L18 10.5", "fill": "none", "stroke": "currentColor", "strokeWidth": "1.5", "strokeLinecap": "round", "strokeLinejoin": "round", "strokeMiterlimit": "10", "transform": "translate(0 -0.32)"}],
  ],
} as const satisfies Record<string, readonly NeatElement[]>;

export type NeatName = keyof typeof NEAT;
