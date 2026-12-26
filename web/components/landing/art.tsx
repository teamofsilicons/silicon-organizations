/* eslint-disable @next/next/no-img-element -- small static files that next/image would only wrap in script. */
import { ArrowUpRight } from "lucide-react";
import identity from "@/assets/landing/identity.svg";
import tosMark from "@/assets/landing/tos-mark.svg";
import { companyPages } from "@/lib/server/endpoints";
import styles from "./reading.module.css";

function Spark({
  x,
  y,
  size,
  color,
}: {
  x: number;
  y: number;
  size: number;
  color: string;
}) {
  return (
    <path
      transform={`translate(${x} ${y}) scale(${size / 10})`}
      fill={color}
      d="M0-10C1-3 3-1 10 0C3 1 1 3 0 10C-1 3-3 1-10 0C-3-1-1-3 0-10Z"
    />
  );
}

export function Cursors() {
  return (
    <span
      className={`${styles.art} ${styles.cursors}`}
      data-reaction="high-five"
      aria-hidden="true"
    >
      <svg data-picture="" viewBox="0 0 88 60" fill="none">
        <defs>
          <linearGradient id="cursor-blue" x2=".2" y2="1">
            <stop stopColor="#6ebcff" />
            <stop offset="1" stopColor="#2841ed" />
          </linearGradient>
          <linearGradient id="cursor-orange" x2=".65" y2="1">
            <stop stopColor="#ffb052" />
            <stop offset="1" stopColor="#ff562f" />
          </linearGradient>
        </defs>
        <g stroke="white" strokeLinejoin="round" strokeWidth="3.5">
          <path
            className={styles.orange}
            d="M42 6 5 23Q1 25 6 27L19 31 10 42 17 48 28 37 33 49Q35 53 36 48L45 9Q46 5 42 6Z"
            fill="url(#cursor-orange)"
          />
          <path
            className={styles.blueCursor}
            d="M46 16 83 29Q87 31 82 33L70 38 80 48 73 55 62 44 57 56Q55 60 54 55L43 19Q42 15 46 16Z"
            fill="url(#cursor-blue)"
          />
        </g>
      </svg>
      <svg className={styles.effect} viewBox="0 0 100 100">
        <g data-rays="" strokeWidth="2.5" strokeLinecap="round">
          {["#4470ff", "#ff924b", "#6fcaff", "#ffbd39", "#9475ff"].map(
            (color, i) => (
              <path
                key={color}
                transform={`rotate(${(i - 2) * 38} 50 33)`}
                d={i % 2 ? "M50 22v-6" : "M50 18v-7"}
                stroke={color}
              />
            ),
          )}
        </g>
        <g data-flash="">
          <Spark x={50} y={32} size={6.4} color="#ffb428" />
        </g>
      </svg>
    </span>
  );
}

export function IdentityCard() {
  return (
    <span
      className={`${styles.art} ${styles.identity}`}
      data-reaction="fan"
      aria-hidden="true"
    >
      <svg className={styles.effect} viewBox="0 0 100 100">
        {["#ffc577", "#9ab4ff"].map((color) => (
          <g key={color} data-card="">
            <rect
              x="-29"
              y="-21"
              width="58"
              height="42"
              rx="6"
              fill={color}
              stroke="white"
              strokeWidth="1.5"
            />
            <path
              d="M-20-13h10"
              stroke="white"
              strokeWidth="3"
              strokeLinecap="round"
            />
            <circle cx="19" cy="-12" r="3" fill="white" />
          </g>
        ))}
      </svg>
      <img
        data-picture=""
        src={identity.src}
        width={80}
        height={58}
        alt=""
        draggable={false}
      />
    </span>
  );
}

/** The Team of Silicons tile, a link to their site. */
export function TeamOfSilicons() {
  return (
    <a
      className={styles.source}
      href={companyPages()}
      target="_blank"
      rel="noopener noreferrer"
      aria-label="Visit Team of Silicons (opens in a new tab)"
      data-reaction="lift-off"
    >
      <span className={styles.tile} data-picture="" data-sq="surface">
        <img
          src={tosMark.src}
          width={284}
          height={284}
          alt=""
          draggable={false}
        />
      </span>
      <svg
        aria-hidden="true"
        className={styles.effect}
        viewBox="0 0 100 100"
        strokeLinecap="round"
      >
        <path
          stroke="var(--flare-soft)"
          strokeWidth="2"
          d="M70 28l10-10M78 36l10-10"
        />
        <path stroke="var(--flare)" strokeWidth="2" d="M74 32l10-10" />
        <Spark x={67} y={17} size={4} color="var(--flare-soft)" />
        <Spark x={89} y={34} size={4} color="var(--flare)" />
      </svg>
      <span className={styles.arrow} data-sq="surface" aria-hidden="true">
        <ArrowUpRight size="100%" strokeWidth={2.8} />
      </span>
    </a>
  );
}
