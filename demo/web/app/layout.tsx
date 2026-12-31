import type { Metadata } from "next"
import { Inter } from "next/font/google"

import "./globals.css"
import { ThemeProvider } from "@/components/theme-provider"
import { cn } from "@/lib/utils"

// cyrillic-ext has the Kazakh letters ә ғ қ ң ө ұ ү.
const inter = Inter({
  subsets: ["latin", "cyrillic", "cyrillic-ext"],
  variable: "--font-sans",
})

export const metadata: Metadata = {
  title: "Қазақша іздеу · pg_kazsearch",
  description:
    "Қазақша Уикипедиядан іздеу: PostgreSQL-дің кәдімгі іздеуі мен pg_kazsearch-ті салыстырыңыз.",
}

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>) {
  return (
    <html
      lang="kk"
      suppressHydrationWarning
      className={cn("font-sans antialiased", inter.variable)}
    >
      <body>
        <ThemeProvider>{children}</ThemeProvider>
      </body>
    </html>
  )
}
