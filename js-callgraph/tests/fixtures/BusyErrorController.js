sap.ui.define(["sap/ui/core/mvc/Controller"], function(Controller) {
  return Controller.extend("com.example.BusyError", {
    onLoad: function() {
      this.getView().getModel().read("/Items", {
        success: function() { this.getView().setBusy(false); },
        error: function() { this.getView().setBusy(true); }
      });
    },
    onSave: function() {
      this.getView().getModel().create("/Items", { key: 1 }, {
        success: function() { this.getView().setBusy(false); }
      });
    }
  });
});
