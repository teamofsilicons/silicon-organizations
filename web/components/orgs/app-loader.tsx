"use client";
import dynamic from "next/dynamic";

/** Split here, in the browser's code: split in the server page, the app would still load with the landing page. */
export const App = dynamic(() => import("./app"));
