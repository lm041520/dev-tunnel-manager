import React from "react";

interface SparklineProps {
  points: number[];
  max?: number;
  color: string;
  height?: number;
}

export const Sparkline: React.FC<SparklineProps> = ({
  points,
  max = 100,
  color,
  height = 38,
}) => {
  const data = points.length >= 2 ? points : [0, 0];
  const width = 220;
  const pad = 2;

  const coords = data.map((v, i) => {
    const x = (i / (data.length - 1)) * width;
    const clamped = Math.max(0, Math.min(max, v));
    const y = height - pad - (clamped / max) * (height - pad * 2);
    return { x, y };
  });

  const linePath = coords
    .map((pt, i) => `${i === 0 ? "M" : "L"}${pt.x.toFixed(1)},${pt.y.toFixed(1)}`)
    .join(" ");
  const areaPath = `${linePath} L${width},${height} L0,${height} Z`;
  const gradId = `sp-${color.replace(/[^a-zA-Z0-9]/g, "")}`;

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      className="w-full overflow-visible"
      style={{ height }}
    >
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.22" />
          <stop offset="100%" stopColor={color} stopOpacity="0.0" />
        </linearGradient>
      </defs>
      <path d={areaPath} fill={`url(#${gradId})`} />
      <path
        d={linePath}
        fill="none"
        stroke={color}
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
};
