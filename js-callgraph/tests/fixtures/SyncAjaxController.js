sap.ui.define(["sap/ui/core/mvc/Controller"], function(Controller) {
  return Controller.extend("com.example.SyncAjax", {
    onLoad: function() {
      jQuery.ajax({ url: "/api", async: false, success: function(d) { return d; } });
    }
  });
});
