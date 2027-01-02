sap.ui.define(["sap/ui/core/mvc/Controller"], function(Controller) {
  return Controller.extend("com.example.NoError", {
    onLoad: function() {
      // success only — no error handler
      this.getView().getModel().read("/Products", {
        success: function(d) { console.log(d); }
      });
    },
    onSave: function() {
      // both handlers — clean
      this.getView().getModel().create("/Products", {}, {
        success: function() {},
        error: function(e) { console.error(e); }
      });
    }
  });
});
