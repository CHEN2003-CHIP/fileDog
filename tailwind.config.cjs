module.exports = {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        ink: "#101217",
        mist: "#f5f7fa",
        line: "#d7dde7",
        accent: "#1177ff",
        accentSoft: "#e8f1ff",
        danger: "#bf2f45",
        success: "#138a54"
      },
      boxShadow: {
        panel: "0 20px 60px rgba(16, 18, 23, 0.08)"
      }
    }
  },
  plugins: []
};
