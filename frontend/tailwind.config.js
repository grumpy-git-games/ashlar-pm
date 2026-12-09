/** @type {import('tailwindcss').Config} */
export default {
  darkMode: 'class',
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        ashlar: {
          dark: '#1E242B',
          surface: '#2A323D',
          light: '#F8F9FA',
          brass: '#C59B27',
          brassBright: '#D4AF37',
        },
      },
    },
  },
  plugins: [],
};
