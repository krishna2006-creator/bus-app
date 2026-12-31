// App configuration constants.

/// Application Configuration - Centralized constants
class AppConfig {
  // Backend Configuration
  static String get apiScheme {
    const override = String.fromEnvironment('API_SCHEME');
    if (override.isNotEmpty) return override;
    return _usesLocalBackend ? 'http' : 'https';
  }

  static String get wsScheme {
    const override = String.fromEnvironment('WS_SCHEME');
    if (override.isNotEmpty) return override;
    return _usesLocalBackend ? 'ws' : 'wss';
  }

  static String get domain {
    const override = String.fromEnvironment('API_DOMAIN');
    if (override.isNotEmpty) {
      return override;
    }

    return 'bus-app-production-e6cfa2fe.up.railway.app';
  }

  static bool get _usesLocalBackend {
    const override = String.fromEnvironment('API_DOMAIN');
    return override.startsWith('localhost') ||
        override.startsWith('127.0.0.1') ||
        override.startsWith('10.0.2.2') ||
        override.startsWith('192.168.');
  }

  static String get baseUrl => '$apiScheme://$domain/api';
  static String get wsUrl => '$wsScheme://$domain';

  // Set ROUTING_BASE_URL to a managed OSRM-compatible service in production.
  static String get routingBaseUrl {
    const override = String.fromEnvironment('ROUTING_BASE_URL');
    return (override.isEmpty ? 'https://router.project-osrm.org' : override)
        .replaceFirst(RegExp(r'/$'), '');
  }

  // API Keys
  static const String googleMapsApiKey = String.fromEnvironment('MAPS_API_KEY',
      defaultValue: 'AIzaSyAaxPNw_ihcEM97viIeqlpiD6XTMgU-6IE');

  // Map Configuration
  // Agni College of Technology, Old Mahabalipuram Road, Thalambur, Chennai – 600130
  // Correct Coordinates: 12.848476, 80.194434 (Agni College of Technology)
  static const double collegeLatitude = 12.848476;
  static const double collegeLongitude = 80.194434;
  static const String collegeName =
      'Agni College of Technology, Old Mahabalipuram Road, Thalambur, Chennai – 600130';

  // Map Zoom Levels
  static const double defaultZoom = 13.0;
  static const double detailedZoom = 15.0;
  static const double trackingZoom = 16.0;

  // Location Update Configuration
  static const Duration locationUpdateInterval = Duration(seconds: 5);
  static const Duration locationCleanupInterval = Duration(minutes: 1);
  static const int driverLocationTimeoutMinutes = 10;
  static const int studentLocationTimeoutMinutes = 5;
  static const int routingRefreshSeconds =
      int.fromEnvironment('ROUTING_REFRESH_SECONDS', defaultValue: 25);
  static Duration get routingRefreshInterval =>
      Duration(seconds: routingRefreshSeconds);

  // WebSocket Configuration
  static const Duration webSocketTimeout = Duration(seconds: 10);
  static const Duration webSocketReconnectInterval = Duration(seconds: 5);

  // GPS Validation Bounds
  static const double minLatitude = -90.0;
  static const double maxLatitude = 90.0;
  static const double minLongitude = -180.0;
  static const double maxLongitude = 180.0;

  // Speed Constraints
  static const double minSpeed = 0.0;
  static const double maxReasonableSpeed = 120.0; // km/h for bus

  // Distance Calculation
  static const double studentToCollegeThresholdMeters = 100.0;
}
